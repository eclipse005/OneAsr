use std::cell::RefCell;
use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Instant;

use gpui_kit::*;
use oneasr_core::HotwordStore;
use oneasr_core::ModelId;
use oneasr_core::settings::Settings;

use crate::app::effects::{AppCommand, AppEffects};
use crate::app::hotwords::reconcile_hotword_group;
use crate::app::task::{Task, TaskPageKind, TaskStatus, accept_input_path};
use crate::app::{Notice, NoticeKind, OneAsrApp};
use crate::i18n::L;
use crate::ui::Screen;
use oneasr_core::i18n::UiLang;
use oneasr_core::task::QueuePageKind;

/// 单页任务汇总计数：五种状态全部独立计数，保证各分项之和恒等于 total。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct PageTaskSummary {
    pub(crate) total: usize,
    pub(crate) pending: usize,
    pub(crate) queued: usize,
    pub(crate) running: usize,
    pub(crate) done: usize,
    pub(crate) error: usize,
}

/// 按页过滤的纯汇总：只统计 `task.page_kind() == page` 的任务（含文稿页未挂文稿的行）。
pub(crate) fn summarize_page_tasks(tasks: &[Task], page: TaskPageKind) -> PageTaskSummary {
    let mut summary = PageTaskSummary::default();
    for task in tasks.iter().filter(|t| t.page_kind() == page) {
        summary.total += 1;
        match task.status {
            TaskStatus::Pending => summary.pending += 1,
            TaskStatus::Queued => summary.queued += 1,
            TaskStatus::Processing => summary.running += 1,
            TaskStatus::Done => summary.done += 1,
            TaskStatus::Error => summary.error += 1,
        }
    }
    summary
}

pub(crate) const UNDO_WINDOW: std::time::Duration = std::time::Duration::from_secs(10);
pub(crate) const CLEAR_CONFIRM_WINDOW: std::time::Duration = std::time::Duration::from_secs(4);
pub(crate) const MAX_DROP_DEPTH: usize = 8;

pub(crate) fn clear_needs_confirm(tasks: &[Task]) -> bool {
    tasks
        .iter()
        .any(|t| matches!(t.status, TaskStatus::Processing | TaskStatus::Queued))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UndoKind {
    Clear,
    Remove,
    Script,
}

/// 一次销毁的撤销凭据：只存被删/被改的行，不存整表——撤销时只把这些行
/// 插回原位（或把文稿还给那一行），期间另一页的新进度、新增行与后来改的
/// 选中都原样保留。`after_*` 是销毁后那一刻的选中：撤销时当前选中还停在
/// 它上面才写回销毁前的选中，用户期间改过选中就尊重新的。
pub(crate) struct UndoState {
    /// 被删的任务（已消毒的副本），与 `positions` 平行：原表下标。
    pub(super) tasks: Vec<Task>,
    pub(super) positions: Vec<usize>,
    /// 文稿移除专用：（任务 id, 还回去的文稿），其余字段不回滚。
    pub(super) script_restore: Option<(String, Option<crate::app::task::StagedTranscript>)>,
    pub(super) selected: Option<String>,
    pub(super) match_selected: Option<String>,
    pub(super) after_selected: Option<String>,
    pub(super) after_match_selected: Option<String>,
    pub(super) multi_selected: HashSet<String>,
    pub(super) match_multi_selected: HashSet<String>,
    pub(super) after_multi_selected: HashSet<String>,
    pub(super) after_match_multi_selected: HashSet<String>,
    pub(crate) removed: usize,
    pub(crate) kind: UndoKind,
    pub(super) at: Instant,
}

fn insert_removed(tasks: &mut Vec<Task>, positions: &[usize], removed: Vec<Task>) {
    for (ix, task) in positions.iter().copied().zip(removed) {
        if tasks.iter().any(|t| t.id == task.id) {
            continue;
        }
        tasks.insert(ix.min(tasks.len()), task);
    }
}

fn restored_page(page: Option<QueuePageKind>, had_path: bool, loaded: bool) -> TaskPageKind {
    if loaded || page == Some(QueuePageKind::Script) || (page.is_none() && had_path) {
        TaskPageKind::Script
    } else {
        TaskPageKind::Auto
    }
}

fn restore_script_row(
    tasks: &mut [Task],
    target: &(String, Option<crate::app::task::StagedTranscript>),
) {
    let (id, staged) = target;
    // 期间这行若已挂上新文稿，新的为准，不拿旧的覆盖它。
    if let Some(task) = tasks.iter_mut().find(|t| &t.id == id)
        && task.transcript.is_none()
    {
        task.transcript = staged.clone();
    }
}

fn restore_selection_for(
    current: &mut Option<String>,
    after: &Option<String>,
    before: &Option<String>,
    tasks: &[Task],
    page: TaskPageKind,
) {
    if current != after {
        return;
    }
    let valid = before
        .as_ref()
        .is_some_and(|id| tasks.iter().any(|t| &t.id == id && t.page_kind() == page));
    *current = if valid { before.clone() } else { after.clone() };
}

fn restore_multi_selection_for(
    current: &mut HashSet<String>,
    after: &HashSet<String>,
    before: &HashSet<String>,
    primary: &Option<String>,
    tasks: &[Task],
    page: TaskPageKind,
) {
    if current == after {
        *current = before
            .iter()
            .filter(|id| tasks.iter().any(|t| &t.id == *id && t.page_kind() == page))
            .cloned()
            .collect();
    }
    if let Some(id) = primary
        && tasks.iter().any(|t| &t.id == id && t.page_kind() == page)
    {
        current.insert(id.clone());
    }
}

impl UndoState {
    pub(crate) fn live(&self, now: Instant) -> bool {
        now.duration_since(self.at) < UNDO_WINDOW
    }

    #[cfg(test)]
    pub(super) fn restore(self, tasks: &mut Vec<Task>, selected: &mut Option<String>) {
        if let Some(target) = &self.script_restore {
            restore_script_row(tasks, target);
        } else {
            insert_removed(tasks, &self.positions, self.tasks);
        }
        restore_selection_for(
            selected,
            &self.after_selected,
            &self.selected,
            tasks,
            TaskPageKind::Auto,
        );
    }

    pub(super) fn restore_paged(
        self,
        tasks: &mut Vec<Task>,
        selected: &mut Option<String>,
        match_selected: &mut Option<String>,
        multi_selected: &mut HashSet<String>,
        match_multi_selected: &mut HashSet<String>,
    ) {
        if let Some(target) = &self.script_restore {
            restore_script_row(tasks, target);
        } else {
            insert_removed(tasks, &self.positions, self.tasks);
        }
        restore_selection_for(
            selected,
            &self.after_selected,
            &self.selected,
            tasks,
            TaskPageKind::Auto,
        );
        restore_selection_for(
            match_selected,
            &self.after_match_selected,
            &self.match_selected,
            tasks,
            TaskPageKind::Script,
        );
        restore_multi_selection_for(
            multi_selected,
            &self.after_multi_selected,
            &self.multi_selected,
            selected,
            tasks,
            TaskPageKind::Auto,
        );
        restore_multi_selection_for(
            match_multi_selected,
            &self.after_match_multi_selected,
            &self.match_multi_selected,
            match_selected,
            tasks,
            TaskPageKind::Script,
        );
    }
}

#[cfg(test)]
pub(super) fn snapshot_before_destructive(
    tasks: Vec<Task>,
    selected: Option<String>,
    remove: Option<&str>,
    now: Instant,
    kind: UndoKind,
) -> (Vec<Task>, Option<String>, UndoState) {
    let match_selected = selected.clone();
    let (kept, next_selected, _, undo) = snapshot_before_destructive_paged(
        tasks,
        selected,
        match_selected,
        &|task| remove.is_none_or(|id| task.id == id),
        now,
        kind,
    );
    (kept, next_selected, undo)
}

/// 按页销毁的快照：`remove` 命中的任务离开列表，两页选中各自在
/// 「自己的页面还剩任务」里找落点——自动页选中被删就落到下一条自动任务，
/// 文稿页选中被删就落到下一条匹配任务，互不干扰。
#[cfg(test)]
pub(super) fn snapshot_before_destructive_paged(
    tasks: Vec<Task>,
    selected: Option<String>,
    match_selected: Option<String>,
    remove: &dyn Fn(&Task) -> bool,
    now: Instant,
    kind: UndoKind,
) -> (Vec<Task>, Option<String>, Option<String>, UndoState) {
    let multi = selected.iter().cloned().collect();
    let match_multi = match_selected.iter().cloned().collect();
    let (kept, next_selected, next_match_selected, _, _, undo) =
        snapshot_before_destructive_with_multi(
            tasks,
            selected,
            match_selected,
            multi,
            match_multi,
            remove,
            now,
            kind,
        );
    (kept, next_selected, next_match_selected, undo)
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn snapshot_before_destructive_with_multi(
    tasks: Vec<Task>,
    selected: Option<String>,
    match_selected: Option<String>,
    multi_selected: HashSet<String>,
    match_multi_selected: HashSet<String>,
    remove: &dyn Fn(&Task) -> bool,
    now: Instant,
    kind: UndoKind,
) -> (
    Vec<Task>,
    Option<String>,
    Option<String>,
    HashSet<String>,
    HashSet<String>,
    UndoState,
) {
    let kept: Vec<Task> = tasks.iter().filter(|t| !remove(t)).cloned().collect();
    let pick_after = |current: &Option<String>,
                      before_set: &HashSet<String>,
                      page: TaskPageKind|
     -> (Option<String>, HashSet<String>) {
        let mut next_set: HashSet<String> = before_set
            .iter()
            .filter(|id| kept.iter().any(|t| &t.id == *id && t.page_kind() == page))
            .cloned()
            .collect();
        let next_primary = match current {
            None => None,
            Some(cur) if kept.iter().any(|t| &t.id == cur) => Some(cur.clone()),
            Some(cur) if tasks.iter().any(|t| &t.id == cur && remove(t)) => kept
                .iter()
                .find(|t| t.page_kind() == page && next_set.contains(&t.id))
                .or_else(|| kept.iter().find(|t| t.page_kind() == page))
                .map(|t| t.id.clone()),
            Some(cur) => Some(cur.clone()),
        };
        if let Some(id) = &next_primary
            && kept.iter().any(|t| &t.id == id && t.page_kind() == page)
        {
            next_set.insert(id.clone());
        } else if next_primary.is_none() {
            next_set.clear();
        }
        (next_primary, next_set)
    };
    // 快照只存被删的行（副本消毒：永不还原出 Processing/Queued）：撤销时
    // 只插回这些行，留在表里的行连同它们期间的全部进度原样不动。
    let mut snapshot: Vec<Task> = Vec::new();
    let mut positions: Vec<usize> = Vec::new();
    for (ix, task) in tasks.iter().enumerate() {
        if !remove(task) {
            continue;
        }
        let mut copy = task.clone();
        if matches!(copy.status, TaskStatus::Processing | TaskStatus::Queued) {
            copy.set_status(TaskStatus::Pending);
            copy.queue_seq = None;
        }
        snapshot.push(copy);
        positions.push(ix);
    }
    let (next_selected, next_multi) = pick_after(&selected, &multi_selected, TaskPageKind::Auto);
    let (next_match_selected, next_match_multi) =
        pick_after(&match_selected, &match_multi_selected, TaskPageKind::Script);
    let removed = tasks.len() - kept.len();
    (
        kept,
        next_selected.clone(),
        next_match_selected.clone(),
        next_multi.clone(),
        next_match_multi.clone(),
        UndoState {
            tasks: snapshot,
            positions,
            script_restore: None,
            after_selected: next_selected,
            after_match_selected: next_match_selected,
            selected,
            match_selected,
            after_multi_selected: next_multi,
            after_match_multi_selected: next_match_multi,
            multi_selected,
            match_multi_selected,
            removed,
            kind,
            at: now,
        },
    )
}

pub(crate) fn next_selection(current: Option<usize>, len: usize, delta: isize) -> Option<usize> {
    if len == 0 {
        return None;
    }
    let len_i = len as isize;
    match current {
        Some(ix) => Some((ix as isize + delta).rem_euclid(len_i) as usize),
        None if delta < 0 => Some(len - 1),
        None => Some(0),
    }
}

pub(crate) fn split_dropped(paths: &[PathBuf]) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut media = Vec::new();
    let mut scripts = Vec::new();
    for path in paths {
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if oneasr_core::transcript::TRANSCRIPT_EXTS.contains(&ext.as_str()) {
            scripts.push(path.clone());
        } else if crate::app::task::is_media_path(path) {
            media.push(path.clone());
        }
    }
    (media, scripts)
}

pub(crate) fn script_target(rows: &[(PathBuf, bool)], script: &std::path::Path) -> Option<usize> {
    let stem = stem_key(script)?;
    rows.iter()
        .position(|(path, attached)| !attached && stem_key(path).as_deref() == Some(stem.as_str()))
}

pub(crate) fn stem_key(path: &std::path::Path) -> Option<String> {
    path.file_stem().map(|s| s.to_string_lossy().to_lowercase())
}

pub(super) fn jumps_to_queue(screen: Screen, added: usize) -> bool {
    added > 0 && !matches!(screen, Screen::Queue | Screen::Transcript)
}

pub(crate) fn expand_dropped_dirs(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for path in paths {
        if path.is_dir() {
            collect_dropped_files(&path, 0, &mut out);
        } else {
            out.push(path);
        }
    }
    out
}

fn collect_dropped_files(dir: &std::path::Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth >= MAX_DROP_DEPTH {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut children: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    children.sort();
    for path in children {
        if path.is_dir() {
            collect_dropped_files(&path, depth + 1, out);
        } else if crate::app::task::is_media_path(&path)
            || oneasr_core::transcript::TRANSCRIPT_EXTS.iter().any(|ext| {
                path.extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case(ext))
            })
        {
            out.push(path);
        }
    }
}

pub(super) fn assign_queue_positions(tasks: &mut [Task], mark_queued: bool) {
    let mut next = 0u64;
    for task in tasks.iter_mut() {
        if matches!(task.status, TaskStatus::Pending | TaskStatus::Queued) && !task.needs_script() {
            task.queue_seq = Some(next);
            if mark_queued {
                task.set_status(TaskStatus::Queued);
            }
            next += 1;
        }
    }
}

/// 多选悬浮条盖住列表底部时的尾留白，与历史页同一高度。
/// 这是为了对齐那条绝对定位的栏，不是一条间距刻度。
pub(crate) const BATCH_BAR_CLEARANCE: f32 = 72.0;

type ViewItemSizesCache = Option<((u8, usize, bool), Rc<Vec<Size<Pixels>>>)>;

#[derive(Clone, Debug)]
struct RowSwipeSelect {
    page: TaskPageKind,
    anchor_id: String,
    last_id: String,
    base_selected: HashSet<String>,
    select_value: bool,
    additive: bool,
    active: bool,
}

#[derive(Default)]
pub(crate) struct QueueState {
    pub(super) tasks: Vec<Task>,
    /// 自动转写页的选中行（与文稿页的选中互不影响）。
    pub(super) selected: Option<String>,
    /// 文稿匹配页的选中行。
    pub(super) match_selected: Option<String>,
    /// 自动转写页的多选集合（单选时仅含 `selected`）。
    pub(super) multi_selected: HashSet<String>,
    /// 文稿匹配页的多选集合（单选时仅含 `match_selected`）。
    pub(super) match_multi_selected: HashSet<String>,
    /// Shift 连续框选锚点（按页独立）。
    selection_anchor: Option<String>,
    match_selection_anchor: Option<String>,
    /// 鼠标左键按住滑选状态（像相册一样拖过多行连选/反选）。
    row_swipe: Option<RowSwipeSelect>,
    pub(super) undo: Option<UndoState>,
    /// 清空二次确认绑页：内层 `None` 是整表清空（仅测试入口）。
    clear_confirm: Option<(Option<TaskPageKind>, Instant)>,
    /// 按页视图的行高缓存：键为 (页面代码, 视图内任务数)。
    view_item_sizes_cache: RefCell<ViewItemSizesCache>,
}

impl QueueState {
    pub(crate) fn tasks(&self) -> &[Task] {
        &self.tasks
    }

    pub(crate) fn selected_id(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    pub(crate) fn match_selected_id(&self) -> Option<&str> {
        self.match_selected.as_deref()
    }

    pub(crate) fn set_match_selected(&mut self, id: Option<String>) {
        self.match_selected = id.clone();
        self.match_selection_anchor = id.clone();
        self.match_multi_selected.clear();
        if let Some(id) = id {
            self.match_multi_selected.insert(id);
        }
    }

    /// 某页在全量任务表中的下标序列（虚拟列表按它渲染，行号不进领域状态）。
    pub(crate) fn view_indices(&self, page: TaskPageKind) -> Vec<usize> {
        self.tasks
            .iter()
            .enumerate()
            .filter(|(_, task)| task.page_kind() == page)
            .map(|(ix, _)| ix)
            .collect()
    }

    pub(crate) fn view_len(&self, page: TaskPageKind) -> usize {
        self.tasks.iter().filter(|t| t.page_kind() == page).count()
    }

    /// 某页视图内某任务的位置（视图下标，虚拟列表滚动用）。
    pub(crate) fn view_position(&self, page: TaskPageKind, id: &str) -> Option<usize> {
        self.view_indices(page)
            .iter()
            .position(|&ix| self.tasks[ix].id == id)
    }

    /// 按页行高表：以「页 + 视图任务数 + 是否带批量栏尾留白」为键缓存。
    /// 无尾调用的复用合同与以前一致（同一长度连续调用返回同一 `Rc`）。
    /// 界面走 [`Self::item_sizes_with_tail`]；这个无尾入口只留给缓存合同的单测。
    #[cfg(test)]
    pub(crate) fn item_sizes_for(&self, page: TaskPageKind) -> Rc<Vec<Size<Pixels>>> {
        self.item_sizes_with_tail(page, false)
    }

    /// `tail` 且本页有行时，在末尾多一条 [`BATCH_BAR_CLEARANCE`] 高的留白。
    /// 空列表不加：没有末行就不存在被栏挡住的问题。
    pub(crate) fn item_sizes_with_tail(
        &self,
        page: TaskPageKind,
        tail: bool,
    ) -> Rc<Vec<Size<Pixels>>> {
        let len = self.view_len(page);
        let with_tail = tail && len > 0;
        let key_page = match page {
            TaskPageKind::Auto => 0u8,
            TaskPageKind::Script => 1u8,
        };
        let key = (key_page, len, with_tail);
        let mut cache = self.view_item_sizes_cache.borrow_mut();
        if let Some((cached, sizes)) = cache.as_ref()
            && *cached == key
        {
            return sizes.clone();
        }
        let mut rows = Vec::with_capacity(len + usize::from(with_tail));
        rows.extend((0..len).map(|_| size(px(0.0), px(crate::design::tokens::size::ROW_2))));
        if with_tail {
            rows.push(size(px(0.0), px(BATCH_BAR_CLEARANCE)));
        }
        let sizes = Rc::new(rows);
        *cache = Some((key, sizes.clone()));
        sizes
    }

    /// 任务在两页之间的归属变了（挂上文稿）时，把两页选中拨正：
    /// 选中行若已不在本页，落到本页第一条，没有则无选中。
    pub(crate) fn reconcile_selections(&mut self) {
        self.reconcile_page_selection(TaskPageKind::Auto);
        self.reconcile_page_selection(TaskPageKind::Script);
    }

    fn reconcile_page_selection(&mut self, page: TaskPageKind) {
        let valid_ids: HashSet<String> = self
            .tasks
            .iter()
            .filter(|t| t.page_kind() == page)
            .map(|t| t.id.clone())
            .collect();
        let (primary, set, anchor) = match page {
            TaskPageKind::Auto => (
                &mut self.selected,
                &mut self.multi_selected,
                &mut self.selection_anchor,
            ),
            TaskPageKind::Script => (
                &mut self.match_selected,
                &mut self.match_multi_selected,
                &mut self.match_selection_anchor,
            ),
        };
        set.retain(|id| valid_ids.contains(id));
        let primary_valid = primary.as_ref().is_some_and(|id| valid_ids.contains(id));
        if !primary_valid && primary.is_some() {
            *primary = self
                .tasks
                .iter()
                .find(|t| t.page_kind() == page && set.contains(&t.id))
                .or_else(|| self.tasks.iter().find(|t| t.page_kind() == page))
                .map(|t| t.id.clone());
        }
        if let Some(id) = primary.as_ref() {
            set.insert(id.clone());
        } else {
            set.clear();
        }
        if anchor
            .as_ref()
            .is_some_and(|id| !valid_ids.contains(id) || !set.contains(id))
        {
            *anchor = primary.clone();
        }
    }

    pub(crate) fn find_task(&self, id: &str) -> Option<&Task> {
        self.tasks.iter().find(|t| t.id == id)
    }

    pub(crate) fn find_task_mut(&mut self, id: &str) -> Option<&mut Task> {
        self.tasks.iter_mut().find(|t| t.id == id)
    }

    pub(crate) fn selected_task(&self) -> Option<&Task> {
        let id = self.selected.as_deref()?;
        self.find_task(id)
    }

    pub(crate) fn match_selected_task(&self) -> Option<&Task> {
        let id = self.match_selected.as_deref()?;
        self.find_task(id)
    }

    pub(crate) fn undo_live(&self, now: Instant) -> Option<&UndoState> {
        self.undo.as_ref().filter(|u| u.live(now))
    }

    pub(crate) fn expire_undo(&mut self, now: Instant) -> bool {
        self.undo.take_if(|u| !u.live(now)).is_some()
    }

    pub(crate) fn clear_armed_for(&self, now: Instant, page: Option<TaskPageKind>) -> bool {
        self.clear_confirm.is_some_and(|(armed_page, at)| {
            armed_page == page && now.saturating_duration_since(at) < CLEAR_CONFIRM_WINDOW
        })
    }

    pub(crate) fn expire_clear_confirm(&mut self, now: Instant) -> bool {
        self.clear_confirm
            .take_if(|(_, at)| now.saturating_duration_since(*at) >= CLEAR_CONFIRM_WINDOW)
            .is_some()
    }

    pub(crate) fn has_running_or_queued(&self) -> bool {
        self.tasks
            .iter()
            .any(|t| matches!(t.status, TaskStatus::Processing | TaskStatus::Queued))
    }

    pub(crate) fn next_queued_id(&self) -> Option<String> {
        self.tasks
            .iter()
            .filter(|t| t.status == TaskStatus::Queued)
            .min_by_key(|t| t.queue_seq.unwrap_or(u64::MAX))
            .map(|t| t.id.clone())
    }

    pub(crate) fn enqueue(&mut self, id: &str) {
        let seq = self
            .tasks
            .iter()
            .filter_map(|t| t.queue_seq)
            .max()
            .unwrap_or(0)
            + 1;
        if let Some(t) = self.find_task_mut(id) {
            t.set_status(TaskStatus::Queued);
            t.queue_seq = Some(seq);
        }
    }

    pub(crate) fn assign_positions(&mut self, mark_queued: bool) {
        assign_queue_positions(&mut self.tasks, mark_queued);
    }

    pub(crate) fn reset_queued_to_pending(&mut self) {
        self.reset_queued_to_pending_for(None);
    }

    pub(crate) fn reset_queued_to_pending_for(&mut self, page: Option<TaskPageKind>) {
        for t in &mut self.tasks {
            if t.status == TaskStatus::Queued && page.is_none_or(|want| t.page_kind() == want) {
                t.set_status(TaskStatus::Pending);
                t.queue_seq = None;
            }
        }
    }

    pub(crate) fn dirty_script_names(&self) -> Vec<String> {
        self.tasks
            .iter()
            .filter(|t| t.script().is_some_and(|s| s.dirty()))
            .map(|t| t.name.clone())
            .collect()
    }

    pub(crate) fn has_dirty_script(&self) -> bool {
        self.tasks
            .iter()
            .any(|t| t.script().is_some_and(|s| s.dirty()))
    }

    pub(crate) fn first_dirty_script(&self) -> Option<(&str, &str)> {
        self.tasks
            .iter()
            .find(|t| t.script().is_some_and(|s| s.dirty()))
            .map(|t| (t.id.as_str(), t.name.as_str()))
    }

    /// 先把所有待保存的文稿内容都算好/校验完，再逐份落盘；任何一份
    /// 预校验失败时一份都不写，避免退出/批量开始被挡住前已改了一半磁盘。
    fn save_matching_dirty_scripts(
        &mut self,
        mut select: impl FnMut(&Task) -> bool,
    ) -> (usize, Vec<String>) {
        let mut prepared: Vec<(String, String, PathBuf, String)> = Vec::new();
        let mut errors = Vec::new();
        for task in &self.tasks {
            if !select(task) {
                continue;
            }
            let Some(st) = task.script() else {
                continue;
            };
            match st.prepare_save() {
                Ok((path, payload)) => {
                    prepared.push((task.id.clone(), task.name.clone(), path, payload));
                }
                Err(err) => errors.push(format!("{}：{err}", task.name)),
            }
        }
        if !errors.is_empty() {
            return (0, errors);
        }
        let mut saved = 0usize;
        for (id, name, path, payload) in prepared {
            let outcome = self
                .find_task_mut(&id)
                .and_then(|t| t.script_mut())
                .map(|st| st.commit_save(&path, payload));
            match outcome {
                Some(Ok(())) => saved += 1,
                Some(Err(err)) => errors.push(format!("{name}：{err}")),
                None => {}
            }
        }
        (saved, errors)
    }

    pub(crate) fn save_dirty_scripts(&mut self) -> (usize, Vec<String>) {
        // 只读格式（VTT / ASS）与无源文件文稿只把编辑留在内存里供本次
        // 打轴使用，不能因为无法回写原文件而挡住「保存并退出」。
        self.save_matching_dirty_scripts(|t| {
            t.script()
                .is_some_and(|s| s.dirty() && s.can_save_in_place())
        })
    }

    /// 开始任务前保存指定行里可回写的脏文稿；SRT 拆行不匹配保持原行为，
    /// 只留在内存里，不在这里报错。
    pub(crate) fn save_ready_scripts(&mut self, ids: &[String]) -> Result<usize, String> {
        let target: HashSet<&str> = ids.iter().map(String::as_str).collect();
        let (saved, errors) = self.save_matching_dirty_scripts(|t| {
            target.contains(t.id.as_str())
                && t.script().is_some_and(|s| {
                    s.dirty() && s.can_save_in_place() && !s.is_srt_line_count_mismatch()
                })
        });
        if let Some(err) = errors.into_iter().next() {
            Err(err)
        } else {
            Ok(saved)
        }
    }

    pub(crate) fn records(&self) -> Vec<oneasr_core::task::QueueRecord> {
        self.tasks
            .iter()
            .filter(|task| task.status != TaskStatus::Done)
            .map(|task| oneasr_core::task::QueueRecord {
                page_kind: Some(match task.page_kind() {
                    TaskPageKind::Auto => QueuePageKind::Auto,
                    TaskPageKind::Script => QueuePageKind::Script,
                }),
                id: task.id.clone(),
                path: task.path.display().to_string(),
                name: task.name.clone(),
                size_bytes: task.size_bytes,
                duration_secs: task.duration_seconds(),
                language: task.language.clone(),
                hotword_group: task.hotword_group.clone(),
                transcript: task
                    .transcript
                    .as_ref()
                    .and_then(|staged| staged.path.as_ref())
                    .map(|path| path.display().to_string()),
                output_file: task
                    .output_file
                    .as_ref()
                    .map(|path| path.display().to_string()),
                status: match task.status {
                    TaskStatus::Processing => "running",
                    TaskStatus::Queued => "queued",
                    _ => "pending",
                }
                .to_owned(),
                queue_seq: task.queue_seq,
                asr_model: task.models.as_ref().map(|m| m.asr.as_str().to_owned()),
                aligner_model: task.models.as_ref().map(|m| m.aligner.as_str().to_owned()),
                native_timestamps: task.models.as_ref().map(|m| m.native_timestamps),
            })
            .collect()
    }

    pub(crate) fn save_index(&self) {
        oneasr_core::task::save_index(&oneasr_core::paths::data_dir(), &self.records());
    }

    pub(crate) fn restore(&mut self, settings: &Settings) -> AppEffects {
        let data_root = oneasr_core::paths::data_dir();
        let records = oneasr_core::task::load_index(&data_root);
        if records.is_empty() {
            return AppEffects::default();
        }
        let mut interrupted = 0usize;
        let mut probe_commands = Vec::new();
        for record in records {
            let interrupted_row = record.restored().interrupted;
            let path = PathBuf::from(&record.path);
            let mut task = Task::from_path(path.clone(), record.language.clone());
            // from_path 已探测：文件在（含 0 字节）用实际大小；缺失/不可访问回填记录大小。
            if task.source_availability.is_unavailable() {
                task.size_bytes = record.size_bytes;
            }
            task.id = record.id;
            crate::app::task::bump_task_id_counter(&task.id);
            task.hotword_group = record.hotword_group;
            if let Some(secs) = record.duration_secs {
                task.duration = crate::app::task::DurationState::Known(secs);
            } else if task.source_availability.is_unavailable() {
                task.duration = crate::app::task::DurationState::Unknown;
            } else {
                probe_commands.push(AppCommand::ProbeDuration {
                    id: task.id.clone(),
                    path,
                });
            }
            if let Some(raw) = record.transcript.as_ref().map(PathBuf::from)
                && let Ok(transcript) = oneasr_core::transcript::read_transcript(&raw)
            {
                task.transcript =
                    Some(crate::app::task::StagedTranscript::from_core_with_language(
                        &transcript,
                        Some(raw),
                        &task.language,
                    ));
            }
            task.page = restored_page(
                record.page_kind,
                record.transcript.is_some(),
                task.has_script(),
            );
            task.output_file = record.output_file.as_ref().map(PathBuf::from);
            if let (Some(asr), Some(aligner)) =
                (record.asr_model.as_deref(), record.aligner_model.as_deref())
            {
                task.models = Some(crate::app::task::TaskModels {
                    asr: ModelId::parse_asr(asr),
                    aligner: ModelId::parse_aligner(aligner),
                    native_timestamps: record.native_timestamps.unwrap_or(false),
                });
            }
            if interrupted_row {
                interrupted += 1;
                task.interrupted = true;
                task.set_status(TaskStatus::Error);
                task.error = None;
                task.resume_hint =
                    crate::app::runner::RunnerState::resume_hint_for(&task, settings);
            }
            self.tasks.push(task);
        }
        let keep: Vec<String> = self
            .tasks
            .iter()
            .map(|task| oneasr_core::task::work_dir_name(&task.path))
            .collect();
        oneasr_core::task::gc_work(
            &data_root,
            &keep,
            std::time::Duration::from_secs(7 * 24 * 3600),
            std::time::SystemTime::now(),
        );
        let mut fx = AppEffects::notice(Notice::info(crate::i18n::queue_restored(
            self.tasks.len(),
            interrupted,
        )));
        fx.commands.extend(probe_commands);
        fx
    }

    pub(crate) fn add_paths(
        &mut self,
        paths: Vec<PathBuf>,
        settings: &Settings,
        hotwords: &HotwordStore,
        screen: Screen,
    ) -> AppEffects {
        let paths = expand_dropped_dirs(paths);
        let (media, mut scripts) = split_dropped(&paths);
        let allow_scripts = screen == Screen::Transcript;
        let default_page = if allow_scripts {
            TaskPageKind::Script
        } else {
            TaskPageKind::Auto
        };
        let first_new = self.tasks.len();
        let mut added = 0usize;
        let mut effects = AppEffects::notify().with_save_queue();
        for path in media.iter().cloned() {
            if !accept_input_path(&path) {
                continue;
            }
            if self
                .tasks
                .iter()
                .any(|t| t.path == path && t.page_kind() == default_page)
            {
                continue;
            }
            let asr = settings.selected_asr_id();
            let mut task = Task::from_path(path, settings.language.clone());
            task.page = default_page;
            task.hotword_group = reconcile_hotword_group(
                hotwords,
                asr,
                &task.language,
                hotwords.new_task_group_for_model(asr, &task.language),
            );
            let id = task.id.clone();
            let probe_path = task.path.clone();
            effects.commands.push(AppCommand::ProbeDuration {
                id,
                path: probe_path,
            });
            task.added_at = Some(std::time::Instant::now());
            self.tasks.push(task);
            added += 1;
        }

        let scripts_ignored = !allow_scripts && !scripts.is_empty();
        if scripts_ignored {
            scripts.clear();
        }
        let mut paired = 0usize;
        let mut last_attached: Option<String> = None;
        let mut saw_error = false;
        for script in scripts {
            let rows: Vec<(PathBuf, bool)> = self.tasks[first_new..]
                .iter()
                .map(|t| (t.path.clone(), t.transcript.is_some()))
                .collect();
            let target = script_target(&rows, &script)
                .map(|ix| &self.tasks[first_new + ix])
                .or_else(|| {
                    let stem = stem_key(&script)?;
                    self.tasks[..first_new].iter().find(|t| {
                        t.page_kind() == TaskPageKind::Script
                            && !t.has_script()
                            && stem_key(&t.path).as_ref() == Some(&stem)
                    })
                })
                .map(|t| t.id.clone())
                .or_else(|| {
                    if media.is_empty() {
                        // 空白区/窗口拖入不回退到已挂文稿的选中行：那种替换
                        // 必须走 request_replace 的脏改动确认，不能从队列层
                        // 静默覆盖。只允许给未挂载的选中行补一份文稿。
                        self.match_selected_id()
                            .and_then(|id| {
                                self.tasks
                                    .iter()
                                    .find(|t| t.id == id && t.page_kind() == TaskPageKind::Script)
                            })
                            .filter(|t| !t.has_script())
                            .map(|t| t.id.clone())
                    } else {
                        None
                    }
                });
            let Some(id) = target else {
                effects.notice = Some(Notice::error(crate::i18n::t(L::SCRIPT_NO_MEDIA)));
                saw_error = true;
                continue;
            };
            let attached = self.attach_transcript(&id, script);
            if attached
                .notice
                .as_ref()
                .is_some_and(|notice| notice.kind == NoticeKind::Error)
            {
                saw_error = true;
            }
            if attached.save_queue {
                paired += 1;
                last_attached = Some(id);
            }
            let mut attached = attached;
            if saw_error
                && attached
                    .notice
                    .as_ref()
                    .is_some_and(|notice| notice.kind != NoticeKind::Error)
            {
                // 同一批拖入里已经报过错：成功挂接的提示不能把错误盖掉。
                attached.notice = None;
            }
            effects.merge(attached);
        }
        self.reconcile_selections();
        if let Some(attached_id) = last_attached.clone() {
            self.set_match_selected(Some(attached_id.clone()));
            effects.scroll_match_to = self.view_position(TaskPageKind::Script, &attached_id);
        }
        if scripts_ignored && !saw_error {
            let mut warn = Notice::warn(crate::i18n::t(L::QUEUE_MEDIA_ONLY_NOTICE));
            warn.channel = Some("queue-media-only");
            if added > 0 {
                warn = warn.with_detail(crate::i18n::tasks_added(added));
            }
            effects.notice = Some(warn);
        } else if added > 0 && !saw_error {
            let mut notice = Notice::info(if paired > 0 {
                crate::i18n::script_paired(paired)
            } else {
                crate::i18n::tasks_added(added)
            });
            notice.channel = Some("queue-import");
            effects.notice = Some(notice);
        } else if added == 0
            && paired == 0
            && !saw_error
            && !scripts_ignored
            && effects.notice.is_none()
        {
            effects.notice = Some(Notice::warn(crate::i18n::t(L::DROP_NOTHING_ADDED)));
        }
        if added > 0 {
            if last_attached.is_none() && screen == Screen::Transcript {
                let id = self.tasks[first_new].id.clone();
                effects.scroll_match_to = self.view_position(TaskPageKind::Script, &id);
                self.set_match_selected(Some(id));
            } else if last_attached.is_none() {
                effects.jump_to_queue = jumps_to_queue(screen, added);
                // 自动页虚拟列表按视图下标滚动：滚到最后一条自动任务。
                let last_auto = self
                    .view_indices(TaskPageKind::Auto)
                    .len()
                    .saturating_sub(1);
                effects.scroll_queue_to = Some((last_auto, ScrollStrategy::Bottom));
            }
        }
        effects
    }

    pub(crate) fn remove_task(&mut self, id: &str, now: Instant) -> AppEffects {
        let running = self
            .tasks
            .iter()
            .any(|t| t.id == id && t.status == TaskStatus::Processing);
        let (kept, selected, match_selected, multi, match_multi, snapshot) =
            snapshot_before_destructive_with_multi(
                std::mem::take(&mut self.tasks),
                self.selected.take(),
                self.match_selected.take(),
                std::mem::take(&mut self.multi_selected),
                std::mem::take(&mut self.match_multi_selected),
                &|task| task.id == id,
                now,
                UndoKind::Remove,
            );
        self.tasks = kept;
        self.selected = selected;
        self.match_selected = match_selected;
        self.multi_selected = multi;
        self.match_multi_selected = match_multi;
        self.reconcile_selections();
        self.undo = Some(snapshot);
        let mut effects = AppEffects::notify().with_save_queue();
        if running {
            effects.commands.push(AppCommand::StopTask(id.to_owned()));
        }
        effects
    }

    /// 批量删除多选行：运行中任务跳过（避免误杀转写），其余行一次入撤销快照。
    pub(crate) fn remove_tasks(&mut self, ids: &[String], now: Instant) -> AppEffects {
        let target: HashSet<&str> = ids.iter().map(String::as_str).collect();
        if target.is_empty() {
            return AppEffects::default();
        }
        let removable: HashSet<String> = self
            .tasks
            .iter()
            .filter(|t| target.contains(t.id.as_str()) && !t.status.locks_row_actions())
            .map(|t| t.id.clone())
            .collect();
        if removable.is_empty() {
            return AppEffects::notice(Notice::warn(crate::i18n::t(L::WHY_LOCKED)));
        }
        let (kept, selected, match_selected, multi, match_multi, snapshot) =
            snapshot_before_destructive_with_multi(
                std::mem::take(&mut self.tasks),
                self.selected.take(),
                self.match_selected.take(),
                std::mem::take(&mut self.multi_selected),
                std::mem::take(&mut self.match_multi_selected),
                &|task| removable.contains(&task.id),
                now,
                UndoKind::Remove,
            );
        self.tasks = kept;
        self.selected = selected;
        self.match_selected = match_selected;
        self.multi_selected = multi;
        self.match_multi_selected = match_multi;
        self.reconcile_selections();
        self.undo = Some(snapshot);
        AppEffects::notify().with_save_queue()
    }

    #[cfg(test)]
    pub(crate) fn clear_all(&mut self, now: Instant) -> AppEffects {
        self.clear_matching(now, None, &|_| true)
    }

    /// 只清一页：另一页的任务原样保留，选中也只在本页里找落点。
    pub(crate) fn clear_page(&mut self, now: Instant, page: TaskPageKind) -> AppEffects {
        self.clear_matching(now, Some(page), &move |task: &Task| {
            task.page_kind() == page
        })
    }

    fn clear_matching(
        &mut self,
        now: Instant,
        page: Option<TaskPageKind>,
        remove: &dyn Fn(&Task) -> bool,
    ) -> AppEffects {
        let filtered: Vec<Task> = self.tasks.iter().filter(|t| remove(t)).cloned().collect();
        let needs = clear_needs_confirm(&filtered);
        // 二次确认绑本次清空的页：自动页点下的确认不能被文稿页直接借走。
        let armed = self.clear_armed_for(now, page);
        if needs && !armed {
            self.clear_confirm = Some((page, now));
            return AppEffects::notice(Notice::warn(crate::i18n::t(L::CLEAR_RUNNING_CONFIRM)));
        }
        self.clear_confirm = None;
        let running_removed: Vec<String> = filtered
            .iter()
            .filter(|t| t.status == TaskStatus::Processing)
            .map(|t| t.id.clone())
            .collect();
        let (kept, selected, match_selected, multi, match_multi, snapshot) =
            snapshot_before_destructive_with_multi(
                std::mem::take(&mut self.tasks),
                self.selected.take(),
                self.match_selected.take(),
                std::mem::take(&mut self.multi_selected),
                std::mem::take(&mut self.match_multi_selected),
                remove,
                now,
                UndoKind::Clear,
            );
        self.tasks = kept;
        self.selected = selected;
        self.match_selected = match_selected;
        self.multi_selected = multi;
        self.match_multi_selected = match_multi;
        self.reconcile_selections();
        self.undo = Some(snapshot);
        let mut effects = AppEffects::notify().with_save_queue();
        // 只定点停被清走的运行行（与删单行同一条路）：另一页正在跑的行、
        // 共享队列里它的排队顺序都不动——它跑完后调度自然取下一条。
        for id in running_removed {
            effects.commands.push(AppCommand::StopTask(id));
        }
        effects
    }

    pub(crate) fn undo_last(&mut self, now: Instant, running_id: Option<&str>) -> AppEffects {
        match self.undo.take_if(|u| u.live(now)) {
            Some(state) => {
                let live_running = running_id.and_then(|rid| self.find_task(rid).cloned());
                state.restore_paged(
                    &mut self.tasks,
                    &mut self.selected,
                    &mut self.match_selected,
                    &mut self.multi_selected,
                    &mut self.match_multi_selected,
                );
                // 增量恢复不碰活行；这一笔只兜「恢复行恰好就是正在跑的那条」：
                // 它的消毒副本是 Pending，换回活副本才不把它打回待处理。
                if let Some(active) = live_running
                    && active.status == TaskStatus::Processing
                    && let Some(slot) = self.find_task_mut(&active.id)
                    && slot.status != TaskStatus::Processing
                {
                    *slot = active;
                }
                self.reconcile_selections();
                AppEffects::notice(Notice::info(crate::i18n::t(L::UNDONE))).with_save_queue()
            }
            None => {
                self.undo = None;
                AppEffects::notify()
            }
        }
    }

    pub(crate) fn select(&mut self, id: &str) {
        self.selected = Some(id.to_owned());
        self.selection_anchor = Some(id.to_owned());
        self.multi_selected.clear();
        self.multi_selected.insert(id.to_owned());
        // 选中一条文稿匹配任务时，文稿页的选中也跟着停在这条上：
        // 从队列点开它的文稿、在匹配页回看时，落点一致。
        if self
            .find_task(id)
            .is_some_and(|t| t.page_kind() == TaskPageKind::Script)
        {
            self.set_match_selected(Some(id.to_owned()));
        }
    }

    pub(crate) fn select_match(&mut self, id: &str) {
        self.set_match_selected(Some(id.to_owned()));
    }

    pub(crate) fn clear_selection(&mut self) -> bool {
        let had = self.selected.is_some() || !self.multi_selected.is_empty();
        self.selected = None;
        self.selection_anchor = None;
        self.multi_selected.clear();
        had
    }

    pub(crate) fn clear_match_selection(&mut self) -> bool {
        let had = self.match_selected.is_some() || !self.match_multi_selected.is_empty();
        self.match_selected = None;
        self.match_selection_anchor = None;
        self.match_multi_selected.clear();
        had
    }

    fn selected_for(&self, page: TaskPageKind) -> Option<&str> {
        match page {
            TaskPageKind::Auto => self.selected_id(),
            TaskPageKind::Script => self.match_selected_id(),
        }
    }

    fn set_selected_for(&mut self, page: TaskPageKind, id: Option<String>) {
        match page {
            TaskPageKind::Auto => {
                self.selected = id.clone();
                self.selection_anchor = id.clone();
                self.multi_selected.clear();
                if let Some(id) = id {
                    self.multi_selected.insert(id);
                }
            }
            TaskPageKind::Script => self.set_match_selected(id),
        }
    }

    fn multi_set(&self, page: TaskPageKind) -> &HashSet<String> {
        match page {
            TaskPageKind::Auto => &self.multi_selected,
            TaskPageKind::Script => &self.match_multi_selected,
        }
    }

    pub(crate) fn is_selected(&self, page: TaskPageKind, id: &str) -> bool {
        self.selected_for(page) == Some(id) || self.multi_set(page).contains(id)
    }

    pub(crate) fn selected_ids(&self, page: TaskPageKind) -> Vec<String> {
        let set = self.multi_set(page);
        let primary = self.selected_for(page);
        self.tasks
            .iter()
            .filter(|t| {
                t.page_kind() == page && (set.contains(&t.id) || primary == Some(t.id.as_str()))
            })
            .map(|t| t.id.clone())
            .collect()
    }

    pub(crate) fn selected_count(&self, page: TaskPageKind) -> usize {
        let set = self.multi_set(page);
        let primary = self.selected_for(page);
        self.tasks
            .iter()
            .filter(|t| {
                t.page_kind() == page && (set.contains(&t.id) || primary == Some(t.id.as_str()))
            })
            .count()
    }

    pub(crate) fn all_selected(&self, page: TaskPageKind) -> bool {
        let total = self.view_len(page);
        total > 0 && self.selected_count(page) == total
    }

    /// Ctrl/Cmd+点击或点击行复选框：增删单条选中，保持主选中和锚点有效。
    pub(crate) fn toggle_select(&mut self, page: TaskPageKind, id: &str) {
        if !self.find_task(id).is_some_and(|t| t.page_kind() == page) {
            return;
        }
        let ordered: Vec<String> = self
            .view_indices(page)
            .into_iter()
            .map(|ix| self.tasks[ix].id.clone())
            .collect();
        let (primary, set, anchor) = match page {
            TaskPageKind::Auto => (
                &mut self.selected,
                &mut self.multi_selected,
                &mut self.selection_anchor,
            ),
            TaskPageKind::Script => (
                &mut self.match_selected,
                &mut self.match_multi_selected,
                &mut self.match_selection_anchor,
            ),
        };
        if let Some(cur) = primary.as_ref()
            && ordered.iter().any(|x| x == cur)
        {
            set.insert(cur.clone());
        }
        if set.remove(id) {
            if primary.as_deref() == Some(id) {
                let removed_pos = ordered.iter().position(|x| x == id).unwrap_or(0);
                *primary = ordered[removed_pos..]
                    .iter()
                    .find(|x| set.contains(*x))
                    .or_else(|| {
                        ordered[..removed_pos]
                            .iter()
                            .rev()
                            .find(|x| set.contains(*x))
                    })
                    .cloned();
            }
            if anchor.as_deref() == Some(id) {
                *anchor = primary.clone();
            }
        } else {
            set.insert(id.to_owned());
            *primary = Some(id.to_owned());
            *anchor = Some(id.to_owned());
        }
    }

    /// Shift+点击：从本页锚点到目标行连续框选（保留锚点方便继续调范围）。
    pub(crate) fn range_select(&mut self, page: TaskPageKind, id: &str) {
        let indices = self.view_indices(page);
        let Some(target_ix) = indices.iter().position(|&ix| self.tasks[ix].id == id) else {
            return;
        };
        let ordered: Vec<String> = indices
            .iter()
            .map(|&ix| self.tasks[ix].id.clone())
            .collect();
        let (primary, set, anchor) = match page {
            TaskPageKind::Auto => (
                &mut self.selected,
                &mut self.multi_selected,
                &mut self.selection_anchor,
            ),
            TaskPageKind::Script => (
                &mut self.match_selected,
                &mut self.match_multi_selected,
                &mut self.match_selection_anchor,
            ),
        };
        let anchor_ix = anchor
            .as_deref()
            .or(primary.as_deref())
            .and_then(|aid| ordered.iter().position(|x| x == aid))
            .unwrap_or_else(|| {
                *anchor = Some(id.to_owned());
                target_ix
            });
        if anchor.is_none() {
            *anchor = Some(ordered[anchor_ix].clone());
        }
        let lo = anchor_ix.min(target_ix);
        let hi = anchor_ix.max(target_ix);
        set.clear();
        for item_id in &ordered[lo..=hi] {
            set.insert(item_id.clone());
        }
        *primary = Some(id.to_owned());
    }

    /// Shift+↑/↓：向指定方向扩选（到首尾夹紧不回绕），返回视图下标供滚动定位。
    pub(crate) fn extend_selection(&mut self, page: TaskPageKind, delta: isize) -> Option<usize> {
        let indices = self.view_indices(page);
        if indices.is_empty() {
            return None;
        }
        let ordered: Vec<String> = indices
            .iter()
            .map(|&ix| self.tasks[ix].id.clone())
            .collect();
        let cur_ix = self
            .selected_for(page)
            .and_then(|id| ordered.iter().position(|x| x == id));
        let (start_ix, next_ix) = match cur_ix {
            Some(ix) => {
                let target = (ix as isize + delta).clamp(0, ordered.len() as isize - 1) as usize;
                (ix, target)
            }
            None if delta < 0 => (ordered.len() - 1, ordered.len() - 1),
            None => (0, 0),
        };
        let anchor_missing = match page {
            TaskPageKind::Auto => self
                .selection_anchor
                .as_deref()
                .is_none_or(|a| !ordered.iter().any(|x| x == a)),
            TaskPageKind::Script => self
                .match_selection_anchor
                .as_deref()
                .is_none_or(|a| !ordered.iter().any(|x| x == a)),
        };
        if anchor_missing {
            let start_id = ordered[start_ix].clone();
            match page {
                TaskPageKind::Auto => self.selection_anchor = Some(start_id),
                TaskPageKind::Script => self.match_selection_anchor = Some(start_id),
            }
        }
        let target_id = ordered[next_ix].clone();
        self.range_select(page, &target_id);
        Some(next_ix)
    }

    pub(crate) fn select_all(&mut self, page: TaskPageKind) -> bool {
        let ordered: Vec<String> = self
            .view_indices(page)
            .into_iter()
            .map(|ix| self.tasks[ix].id.clone())
            .collect();
        if ordered.is_empty() {
            return false;
        }
        let (primary, set, anchor) = match page {
            TaskPageKind::Auto => (
                &mut self.selected,
                &mut self.multi_selected,
                &mut self.selection_anchor,
            ),
            TaskPageKind::Script => (
                &mut self.match_selected,
                &mut self.match_multi_selected,
                &mut self.match_selection_anchor,
            ),
        };
        set.clear();
        for id in &ordered {
            set.insert(id.clone());
        }
        if primary
            .as_deref()
            .is_none_or(|id| !ordered.iter().any(|x| x == id))
        {
            *primary = Some(ordered[0].clone());
        }
        if anchor
            .as_deref()
            .is_none_or(|id| !ordered.iter().any(|x| x == id))
        {
            *anchor = primary.clone();
        }
        true
    }

    /// Esc 退出多选：只保留当前主选中行，不丢文档或详情焦点。
    pub(crate) fn collapse_multi_selection(&mut self, page: TaskPageKind) -> bool {
        if self.selected_count(page) <= 1 {
            return false;
        }
        let keep = self.selected_for(page).map(str::to_owned);
        self.set_selected_for(page, keep);
        true
    }

    /// 右键命中行时：若该行已在多选集合内则保留多选，否则单选该行。
    pub(crate) fn prepare_context_menu_selection(&mut self, page: TaskPageKind, id: &str) {
        self.row_swipe = None;
        if self.selected_count(page) >= 2 && self.is_selected(page, id) {
            return;
        }
        match page {
            TaskPageKind::Auto => self.select(id),
            TaskPageKind::Script => self.select_match(id),
        }
    }

    /// 鼠标左键在某行（或其复选框格）按下：记下起点，滑入第二行时才正式进入滑选。
    pub(crate) fn begin_row_swipe(
        &mut self,
        page: TaskPageKind,
        id: &str,
        from_check_tile: bool,
        ctrl_or_cmd: bool,
    ) {
        if !self.find_task(id).is_some_and(|t| t.page_kind() == page) {
            self.row_swipe = None;
            return;
        }
        let base_selected: HashSet<String> = self.selected_ids(page).into_iter().collect();
        let additive = from_check_tile || ctrl_or_cmd;
        let select_value = if additive {
            !base_selected.contains(id)
        } else {
            true
        };
        self.row_swipe = Some(RowSwipeSelect {
            page,
            anchor_id: id.to_owned(),
            last_id: id.to_owned(),
            base_selected,
            select_value,
            additive,
            active: false,
        });
    }

    /// 鼠标左键按住划过某行：按「起点行..=当前行」实时更新选中，往回划自动退选。
    pub(crate) fn update_row_swipe(&mut self, page: TaskPageKind, id: &str) -> bool {
        let Some(swipe) = self.row_swipe.as_mut() else {
            return false;
        };
        if swipe.page != page || swipe.last_id == id {
            return false;
        }
        let ordered: Vec<String> = self
            .tasks
            .iter()
            .filter(|t| t.page_kind() == page)
            .map(|t| t.id.clone())
            .collect();
        let Some(anchor_ix) = ordered.iter().position(|x| x == &swipe.anchor_id) else {
            self.row_swipe = None;
            return false;
        };
        let Some(target_ix) = ordered.iter().position(|x| x == id) else {
            return false;
        };
        swipe.last_id = id.to_owned();
        swipe.active = true;
        let lo = anchor_ix.min(target_ix);
        let hi = anchor_ix.max(target_ix);
        let mut next_set = if swipe.additive {
            swipe.base_selected.clone()
        } else {
            HashSet::new()
        };
        for item_id in &ordered[lo..=hi] {
            if swipe.select_value {
                next_set.insert(item_id.clone());
            } else {
                next_set.remove(item_id);
            }
        }
        let anchor_id = swipe.anchor_id.clone();
        let next_primary = if next_set.contains(id) {
            Some(id.to_owned())
        } else {
            ordered.iter().find(|x| next_set.contains(*x)).cloned()
        };
        let next_anchor = if next_set.contains(&anchor_id) {
            Some(anchor_id)
        } else {
            next_primary.clone()
        };
        match page {
            TaskPageKind::Auto => {
                self.multi_selected = next_set;
                self.selected = next_primary;
                self.selection_anchor = next_anchor;
            }
            TaskPageKind::Script => {
                self.match_multi_selected = next_set;
                self.match_selected = next_primary;
                self.match_selection_anchor = next_anchor;
            }
        }
        true
    }

    /// 结束滑选；若是真正划过多行的滑选，返回 `true` 通知随后的 click 别覆盖多选。
    pub(crate) fn consume_row_swipe_click(&mut self) -> bool {
        self.row_swipe.take().is_some_and(|s| s.active)
    }

    pub(crate) fn end_row_swipe(&mut self) {
        self.row_swipe = None;
    }

    /// 在一页的视图里移动选中（键盘上下键）；返回视图下标供滚动定位。
    pub(crate) fn move_selection(&mut self, page: TaskPageKind, delta: isize) -> Option<usize> {
        let indices = self.view_indices(page);
        if indices.is_empty() {
            return None;
        }
        let current = self
            .selected_for(page)
            .and_then(|id| indices.iter().position(|&ix| self.tasks[ix].id == id));
        let view_ix = next_selection(current, indices.len(), delta)?;
        let id = self.tasks[indices[view_ix]].id.clone();
        self.set_selected_for(page, Some(id));
        Some(view_ix)
    }

    pub(crate) fn summary(&self, page: TaskPageKind, lang: UiLang) -> String {
        let summary = summarize_page_tasks(&self.tasks, page);
        if summary.total == 0 {
            return match page {
                TaskPageKind::Auto if self.tasks.is_empty() => L::QUEUE_EMPTY.get(lang).to_owned(),
                TaskPageKind::Auto => L::QUEUE_EMPTY_AUTO_ONLY.get(lang).to_owned(),
                TaskPageKind::Script => L::MATCH_EMPTY.get(lang).to_owned(),
            };
        }
        crate::i18n::queue_summary_in(lang, &summary)
    }

    pub(crate) fn set_language(
        &mut self,
        id: &str,
        lang: &str,
        asr: ModelId,
        hotwords: &HotwordStore,
    ) -> AppEffects {
        let Some(t) = self
            .find_task_mut(id)
            .filter(|t| !t.status.locks_row_actions())
        else {
            return AppEffects::default();
        };
        t.language = lang.to_owned();
        if let Some(staged) = t.script_mut() {
            staged.set_task_language(lang);
        }
        t.hotword_group =
            reconcile_hotword_group(hotwords, asr, &t.language, t.hotword_group.clone());
        AppEffects::notify().with_save_queue()
    }

    pub(crate) fn set_hotword_group(
        &mut self,
        id: &str,
        group: Option<String>,
        asr: ModelId,
    ) -> AppEffects {
        let Some(t) = self
            .find_task_mut(id)
            .filter(|t| !t.status.locks_row_actions())
        else {
            return AppEffects::default();
        };
        if asr.supports_hotwords(&t.language) {
            t.hotword_group = group;
        }
        AppEffects::notify().with_save_queue()
    }

    pub(crate) fn apply_language_to_all(
        &mut self,
        id: &str,
        asr: ModelId,
        hotwords: &HotwordStore,
    ) -> AppEffects {
        // 「应用到所有任务」按页收口：只改与源行同一页的兄弟行，
        // 自动页的操作不该顺手改掉文稿匹配页那批的语言。
        let Some(source) = self.find_task(id) else {
            return AppEffects::default();
        };
        let (language, page) = (source.language.clone(), source.page_kind());
        let mut changed = 0usize;
        for row in &mut self.tasks {
            if row.id == id || row.status.locks_row_actions() || row.page_kind() != page {
                continue;
            }
            row.language = language.clone();
            if let Some(staged) = row.script_mut() {
                staged.set_task_language(&language);
            }
            row.hotword_group =
                reconcile_hotword_group(hotwords, asr, &row.language, row.hotword_group.take());
            changed += 1;
        }
        AppEffects::notice(Notice::info(crate::i18n::applied_to_all(changed))).with_save_queue()
    }

    pub(crate) fn set_language_for_many(
        &mut self,
        ids: &[String],
        lang: &str,
        asr: ModelId,
        hotwords: &HotwordStore,
    ) -> AppEffects {
        let target: HashSet<&str> = ids.iter().map(String::as_str).collect();
        let mut changed = 0usize;
        for row in &mut self.tasks {
            if !target.contains(row.id.as_str()) || row.status.locks_row_actions() {
                continue;
            }
            row.language = lang.to_owned();
            if let Some(staged) = row.script_mut() {
                staged.set_task_language(lang);
            }
            row.hotword_group =
                reconcile_hotword_group(hotwords, asr, &row.language, row.hotword_group.take());
            changed += 1;
        }
        if changed == 0 {
            return AppEffects::default();
        }
        AppEffects::notice(Notice::info(crate::i18n::applied_to_selected(changed)))
            .with_save_queue()
    }

    pub(crate) fn set_hotword_group_for_many(
        &mut self,
        ids: &[String],
        group: Option<String>,
        asr: ModelId,
        hotwords: &HotwordStore,
    ) -> AppEffects {
        let target: HashSet<&str> = ids.iter().map(String::as_str).collect();
        let mut changed = 0usize;
        for row in &mut self.tasks {
            if !target.contains(row.id.as_str())
                || row.status.locks_row_actions()
                || !asr.supports_hotwords(&row.language)
            {
                continue;
            }
            if let Some(group_id) = group.as_deref()
                && !hotwords.group_matches_language(group_id, &row.language)
            {
                continue;
            }
            row.hotword_group =
                reconcile_hotword_group(hotwords, asr, &row.language, group.clone());
            changed += 1;
        }
        if changed == 0 {
            return AppEffects::default();
        }
        AppEffects::notice(Notice::info(crate::i18n::applied_to_selected(changed)))
            .with_save_queue()
    }

    pub(crate) fn set_duration(&mut self, id: &str, secs: Option<f64>) {
        if let Some(task) = self.find_task_mut(id) {
            task.duration = match secs {
                Some(s) => crate::app::task::DurationState::Known(s),
                None => crate::app::task::DurationState::Unknown,
            };
        }
    }

    #[cfg(test)]
    pub(crate) fn clear_for_test(&mut self) {
        self.tasks.clear();
        self.selected = None;
        self.match_selected = None;
        self.multi_selected.clear();
        self.match_multi_selected.clear();
        self.selection_anchor = None;
        self.match_selection_anchor = None;
        self.row_swipe = None;
        self.undo = None;
        self.clear_confirm = None;
    }
}

impl OneAsrApp {
    pub(crate) fn tasks(&self) -> &[Task] {
        self.queue.tasks()
    }

    pub(crate) fn queue_item_sizes_for(&self, page: TaskPageKind) -> Rc<Vec<Size<Pixels>>> {
        // 批量栏出现（本页选中 ≥2）时才留尾，退场期间选中已经不满 2，与历史页同一条件。
        let tail = self.selected_count_for(page) >= 2;
        self.queue.item_sizes_with_tail(page, tail)
    }

    pub(crate) fn queue_view_indices(&self, page: TaskPageKind) -> Vec<usize> {
        self.queue.view_indices(page)
    }

    pub(crate) fn selected_id(&self) -> Option<&str> {
        self.queue.selected_id()
    }

    pub(crate) fn match_selected_id(&self) -> Option<&str> {
        self.queue.match_selected_id()
    }

    pub(crate) fn is_row_selected(&self, page: TaskPageKind, id: &str) -> bool {
        self.queue.is_selected(page, id)
    }

    pub(crate) fn selected_count_for(&self, page: TaskPageKind) -> usize {
        self.queue.selected_count(page)
    }

    pub(crate) fn selected_ids_for(&self, page: TaskPageKind) -> Vec<String> {
        self.queue.selected_ids(page)
    }

    pub(crate) fn all_selected_for(&self, page: TaskPageKind) -> bool {
        self.queue.all_selected(page)
    }

    pub(crate) fn pick_files(&mut self, cx: &mut Context<Self>) {
        if self.picking {
            return;
        }
        self.picking = true;
        self.apply_effects(
            AppEffects::command(AppCommand::PickFiles {
                include_scripts: self.screen == Screen::Transcript,
            }),
            cx,
        );
    }

    pub(crate) fn add_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let effects = self.queue.add_paths(
            paths,
            self.settings.current(),
            self.hotwords.store(),
            self.screen,
        );
        self.apply_effects(effects, cx);
    }

    pub(crate) fn remove_task(&mut self, id: &str, cx: &mut Context<Self>) {
        // 用户发起的单行删除（行尾垃圾桶、行菜单、文稿页垃圾桶、Delete）
        // 都进这里。正在跑的行与 `remove_tasks`、禁用的垃圾桶同一条锁：
        // 不删、也不把 `StopTask` 发给 worker。`QueueState::remove_task`
        // 仍会在行被强制摘掉时取消会话，那条路径不经过这里。
        if self
            .queue
            .find_task(id)
            .is_some_and(|task| task.status.locks_row_actions())
        {
            self.apply_effects(
                AppEffects::notice(Notice::warn(crate::i18n::t(L::WHY_LOCKED))),
                cx,
            );
            return;
        }
        let effects = self.queue.remove_task(id, Instant::now());
        self.match_borders.get_mut().remove(id);
        self.apply_effects(effects, cx);
    }

    pub(crate) fn remove_selected_on_page(&mut self, page: TaskPageKind, cx: &mut Context<Self>) {
        let ids = self.queue.selected_ids(page);
        if ids.is_empty() {
            return;
        }
        if page == TaskPageKind::Script {
            self.sync_from_transcript_editor(cx);
        }
        let effects = self.queue.remove_tasks(&ids, Instant::now());
        if effects.save_queue {
            let live: HashSet<&str> = self
                .queue
                .tasks()
                .iter()
                .map(|task| task.id.as_str())
                .collect();
            self.match_borders
                .get_mut()
                .retain(|id, _| live.contains(id.as_str()));
        }
        self.apply_effects(effects, cx);
    }

    pub(crate) fn clear_armed_for(&self, page: TaskPageKind) -> bool {
        self.queue.clear_armed_for(Instant::now(), Some(page))
    }

    pub(crate) fn clear_all(&mut self, cx: &mut Context<Self>) {
        // 按页清空：当前在哪一页就清哪一页的任务，另一页不动。
        let page = match self.screen {
            Screen::Transcript => TaskPageKind::Script,
            _ => TaskPageKind::Auto,
        };
        if page == TaskPageKind::Script {
            // 撤销快照取的是队列里的文稿状态：先收下编辑器里尚未同步的
            // 最新正文，否则清空后撤销回来的会是上一版。
            self.sync_from_transcript_editor(cx);
        }
        let running_on_page = self
            .runner
            .running_id()
            .and_then(|id| self.queue.find_task(id))
            .is_some_and(|t| t.page_kind() == page);
        let effects = self.queue.clear_page(Instant::now(), page);
        if effects.save_queue {
            let live: std::collections::HashSet<_> = self
                .queue
                .tasks()
                .iter()
                .map(|task| task.id.as_str())
                .collect();
            self.match_borders
                .get_mut()
                .retain(|id, _| live.contains(id.as_str()));
        }
        if effects.save_queue && running_on_page && self.queue.next_queued_id().is_none() {
            self.runner.clear_batch();
        }
        self.apply_effects(effects, cx);
    }

    pub(crate) fn undo_live(&self) -> Option<&UndoState> {
        self.queue.undo_live(Instant::now())
    }

    pub(crate) fn undo_last(&mut self, cx: &mut Context<Self>) {
        // Ctrl+Z 只撤当前页的东西：字幕编辑页撤条目编辑，队列/文稿页撤队列，
        // 其余页面不把快捷键误接到看不见的队列删除上。
        match self.screen {
            Screen::SubtitleEdit => self.subtitle_undo(cx),
            Screen::Queue | Screen::Transcript => self.undo_queue_last(cx),
            _ => {}
        }
    }

    /// 底栏「撤销」按钮的明确入口：不管当前停在哪一页，点的都是队列删除的撤销。
    pub(crate) fn undo_queue_last(&mut self, cx: &mut Context<Self>) {
        self.transcript_editor_preserve_undo = false;
        let running = self.runner.running_id().map(str::to_owned);
        let effects = self.queue.undo_last(Instant::now(), running.as_deref());
        self.apply_effects(effects, cx);
    }

    pub(crate) fn select(&mut self, id: &str, cx: &mut Context<Self>) {
        self.queue.select(id);
        cx.notify();
    }

    pub(crate) fn select_match(&mut self, id: &str, cx: &mut Context<Self>) {
        self.sync_from_transcript_editor(cx);
        self.queue.select_match(id);
        cx.notify();
    }

    pub(crate) fn clear_selection(&mut self, cx: &mut Context<Self>) {
        if self.queue.clear_selection() {
            cx.notify();
        }
    }

    pub(crate) fn clear_match_selection(&mut self, cx: &mut Context<Self>) {
        self.sync_from_transcript_editor(cx);
        if self.queue.clear_match_selection() {
            cx.notify();
        }
    }

    pub(crate) fn toggle_select_row(
        &mut self,
        page: TaskPageKind,
        id: &str,
        cx: &mut Context<Self>,
    ) {
        if page == TaskPageKind::Script {
            self.sync_from_transcript_editor(cx);
        }
        self.queue.toggle_select(page, id);
        cx.notify();
    }

    pub(crate) fn range_select_row(
        &mut self,
        page: TaskPageKind,
        id: &str,
        cx: &mut Context<Self>,
    ) {
        if page == TaskPageKind::Script {
            self.sync_from_transcript_editor(cx);
        }
        self.queue.range_select(page, id);
        cx.notify();
    }

    pub(crate) fn select_all_on_page(&mut self, page: TaskPageKind, cx: &mut Context<Self>) {
        if page == TaskPageKind::Script {
            self.sync_from_transcript_editor(cx);
        }
        if self.queue.select_all(page) {
            cx.notify();
        }
    }

    pub(crate) fn select_all_rows(&mut self, cx: &mut Context<Self>) {
        match self.screen {
            Screen::Queue => self.select_all_on_page(TaskPageKind::Auto, cx),
            Screen::Transcript => self.select_all_on_page(TaskPageKind::Script, cx),
            Screen::SubtitleEdit => self.subtitle_select_all(cx),
            Screen::History => self.toggle_all_history(true, cx),
            _ => {}
        }
    }

    pub(crate) fn collapse_multi_selection_on_current_page(&mut self) -> bool {
        match self.screen {
            Screen::Queue => self.queue.collapse_multi_selection(TaskPageKind::Auto),
            Screen::Transcript => self.queue.collapse_multi_selection(TaskPageKind::Script),
            _ => false,
        }
    }

    pub(crate) fn prepare_context_menu_selection(
        &mut self,
        page: TaskPageKind,
        id: &str,
        cx: &mut Context<Self>,
    ) {
        if page == TaskPageKind::Script {
            self.sync_from_transcript_editor(cx);
        }
        self.queue.prepare_context_menu_selection(page, id);
        cx.notify();
    }

    pub(crate) fn begin_row_swipe(
        &mut self,
        page: TaskPageKind,
        id: &str,
        from_check_tile: bool,
        ctrl_or_cmd: bool,
    ) {
        self.queue
            .begin_row_swipe(page, id, from_check_tile, ctrl_or_cmd);
    }

    pub(crate) fn update_row_swipe(
        &mut self,
        page: TaskPageKind,
        id: &str,
        cx: &mut Context<Self>,
    ) {
        if page == TaskPageKind::Script {
            self.sync_from_transcript_editor(cx);
        }
        if self.queue.update_row_swipe(page, id) {
            cx.notify();
        }
    }

    pub(crate) fn consume_row_swipe_click(&mut self) -> bool {
        self.queue.consume_row_swipe_click()
    }

    pub(crate) fn end_row_swipe(&mut self) {
        self.queue.end_row_swipe();
    }

    pub(crate) fn selected_task(&self) -> Option<&Task> {
        self.queue.selected_task()
    }

    pub(crate) fn match_selected_task(&self) -> Option<&Task> {
        self.queue.match_selected_task()
    }

    /// 显式「重新检查」源文件：更新缓存的可用性/大小；文件已恢复且时长未知时补探测时长。
    pub(crate) fn recheck_source(&mut self, id: &str, cx: &mut Context<Self>) {
        let mut probe = None;
        let Some(task) = self.queue.find_task_mut(id) else {
            return;
        };
        if task.refresh_source_availability() == crate::app::task::SourceAvailability::Available
            && matches!(task.duration, crate::app::task::DurationState::Unknown)
        {
            probe = Some(task.path.clone());
        }
        let mut fx = AppEffects::notify().with_save_queue();
        if let Some(path) = probe {
            fx = fx.with_command(AppCommand::ProbeDuration {
                id: id.to_owned(),
                path,
            });
        }
        self.apply_effects(fx, cx);
    }

    pub(crate) fn open_task_folder(&mut self, path: &std::path::Path, cx: &mut Context<Self>) {
        self.apply_effects(
            AppEffects::command(AppCommand::RevealPath(path.to_path_buf())),
            cx,
        );
    }

    pub(crate) fn copy_error(&mut self, message: &str, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(message.to_owned()));
        self.notice = Some(Notice::ok(crate::i18n::t(L::ERROR_COPIED).to_owned()));
        cx.notify();
    }

    fn move_queue_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        match self.screen {
            Screen::History => self
                .history
                .update(cx, |view, cx| view.move_selection(delta, false, cx)),
            Screen::Queue => {
                if let Some(ix) = self.queue.move_selection(TaskPageKind::Auto, delta) {
                    self.queue_scroll.scroll_to_item(ix, ScrollStrategy::Center);
                    cx.notify();
                }
            }
            Screen::Transcript => {
                if let Some(ix) = self.queue.move_selection(TaskPageKind::Script, delta) {
                    self.match_scroll.scroll_to_item(ix, ScrollStrategy::Center);
                    cx.notify();
                }
            }
            Screen::SubtitleEdit => self.move_subtitle_selection(delta, cx),
            _ => {}
        }
    }

    pub(crate) fn select_prev_row(&mut self, cx: &mut Context<Self>) {
        self.move_queue_selection(-1, cx);
    }

    pub(crate) fn select_next_row(&mut self, cx: &mut Context<Self>) {
        self.move_queue_selection(1, cx);
    }

    fn extend_queue_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        match self.screen {
            Screen::History => self
                .history
                .update(cx, |view, cx| view.move_selection(delta, true, cx)),
            Screen::Queue => {
                if let Some(ix) = self.queue.extend_selection(TaskPageKind::Auto, delta) {
                    self.queue_scroll.scroll_to_item(ix, ScrollStrategy::Center);
                    cx.notify();
                }
            }
            Screen::Transcript => {
                self.sync_from_transcript_editor(cx);
                if let Some(ix) = self.queue.extend_selection(TaskPageKind::Script, delta) {
                    self.match_scroll.scroll_to_item(ix, ScrollStrategy::Center);
                    cx.notify();
                }
            }
            Screen::SubtitleEdit => self.extend_subtitle_selection(delta, cx),
            _ => {}
        }
    }

    pub(crate) fn extend_prev_row(&mut self, cx: &mut Context<Self>) {
        self.extend_queue_selection(-1, cx);
    }

    pub(crate) fn extend_next_row(&mut self, cx: &mut Context<Self>) {
        self.extend_queue_selection(1, cx);
    }

    pub(crate) fn start_selected_row(&mut self, cx: &mut Context<Self>) {
        let page = match self.screen {
            Screen::Transcript => TaskPageKind::Script,
            _ => TaskPageKind::Auto,
        };
        if self.queue.selected_count(page) >= 2 {
            let ids = self.queue.selected_ids(page);
            let any_startable = ids.iter().any(|id| {
                self.queue.find_task(id).is_some_and(|t| {
                    !matches!(t.status, TaskStatus::Processing | TaskStatus::Queued)
                        && !t.needs_script()
                })
            });
            if any_startable {
                self.start_selected_on_page(page, cx);
            } else {
                self.stop_selected_on_page(page, cx);
            }
            return;
        }
        let task = match self.screen {
            Screen::Transcript => self.match_selected_task().cloned(),
            _ => self.selected_task().cloned(),
        };
        let Some(task) = task else {
            return;
        };
        if task.status.locks_row_actions() || task.status == TaskStatus::Queued {
            self.stop_task(&task.id, cx);
        } else {
            self.start_task(&task.id, cx);
        }
    }

    pub(crate) fn delete_selected_row(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.screen == Screen::SubtitleEdit {
            self.subtitle_delete_cue(cx);
            return;
        }
        if self.screen == Screen::History {
            self.confirm_delete_history(window, cx);
            return;
        }
        let page = match self.screen {
            Screen::Transcript => TaskPageKind::Script,
            _ => TaskPageKind::Auto,
        };
        if self.queue.selected_count(page) >= 2 {
            self.remove_selected_on_page(page, cx);
            return;
        }
        let id = match self.screen {
            Screen::Transcript => self.queue.match_selected_id().map(str::to_owned),
            _ => self.queue.selected_id().map(str::to_owned),
        };
        let Some(id) = id else {
            return;
        };
        self.remove_task(&id, cx);
    }

    pub fn queue_summary(&self, page: TaskPageKind) -> String {
        self.queue.summary(page, self.ui_lang())
    }

    pub(crate) fn set_language(&mut self, id: &str, lang: &str, cx: &mut Context<Self>) {
        let asr = self.settings.current().selected_asr_id();
        let effects = self
            .queue
            .set_language(id, lang, asr, self.hotwords.store());
        self.apply_effects(effects, cx);
    }

    pub(crate) fn set_hotword_group(
        &mut self,
        id: &str,
        group: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let asr = self.settings.current().selected_asr_id();
        let effects = self.queue.set_hotword_group(id, group, asr);
        self.apply_effects(effects, cx);
    }

    pub(crate) fn set_language_for_selected(
        &mut self,
        page: TaskPageKind,
        lang: &str,
        cx: &mut Context<Self>,
    ) {
        let ids = self.queue.selected_ids(page);
        let asr = self.settings.current().selected_asr_id();
        let effects = self
            .queue
            .set_language_for_many(&ids, lang, asr, self.hotwords.store());
        self.apply_effects(effects, cx);
    }

    pub(crate) fn set_hotword_group_for_selected(
        &mut self,
        page: TaskPageKind,
        group: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let ids = self.queue.selected_ids(page);
        let asr = self.settings.current().selected_asr_id();
        let effects =
            self.queue
                .set_hotword_group_for_many(&ids, group, asr, self.hotwords.store());
        self.apply_effects(effects, cx);
    }

    pub(crate) fn apply_language_to_all(&mut self, id: &str, cx: &mut Context<Self>) {
        let asr = self.settings.current().selected_asr_id();
        let effects = self
            .queue
            .apply_language_to_all(id, asr, self.hotwords.store());
        self.apply_effects(effects, cx);
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn page_summary_filters_by_page_and_counts_queued_and_error() {
        let mut a_pending = task("a-pending.wav");
        a_pending.page = TaskPageKind::Auto;
        a_pending.status = TaskStatus::Pending;
        let mut a_queued = task("a-queued.wav");
        a_queued.page = TaskPageKind::Auto;
        a_queued.status = TaskStatus::Queued;
        let mut a_error = task("a-error.wav");
        a_error.page = TaskPageKind::Auto;
        a_error.status = TaskStatus::Error;

        let mut s_attached = task("s-attached.wav");
        s_attached.page = TaskPageKind::Script;
        s_attached.status = TaskStatus::Done;
        // 文稿页未挂文稿的行也算文稿页任务，必须计入 Script 汇总。
        let mut s_unpaired = task("s-unpaired.wav");
        s_unpaired.page = TaskPageKind::Script;
        s_unpaired.status = TaskStatus::Pending;

        let queue = QueueState {
            tasks: vec![
                a_pending.clone(),
                a_queued.clone(),
                a_error.clone(),
                s_attached,
                s_unpaired,
            ],
            ..Default::default()
        };
        let auto = super::summarize_page_tasks(&queue.tasks, TaskPageKind::Auto);
        assert_eq!(auto.total, 3, "Auto 页只能算 Auto 3，不能混入 Script 2");
        assert_eq!(auto.pending, 1);
        assert_eq!(auto.queued, 1, "Queued 必须单独计入明细");
        assert_eq!(auto.error, 1, "Error 必须单独计入明细");
        assert_eq!(auto.done, 0);
        assert_eq!(auto.running, 0);

        let script = super::summarize_page_tasks(&queue.tasks, TaskPageKind::Script);
        assert_eq!(script.total, 2, "Script 汇总要包含未挂文稿行");
        assert_eq!(script.pending, 1);
        assert_eq!(script.done, 1);
        assert_eq!(
            script.queued + script.running + script.error + script.pending + script.done,
            2
        );

        let zh_auto = queue.summary(TaskPageKind::Auto, UiLang::Zh);
        assert!(zh_auto.starts_with("3 个任务"), "中文 Auto 摘要：{zh_auto}");
        for part in ["1 待处理", "1 排队中", "1 失败"] {
            assert!(zh_auto.contains(part), "Auto 摘要缺 {part}：{zh_auto}");
        }
        assert!(
            !zh_auto.contains("完成"),
            "Auto 页没有 Done，不能出现完成计数：{zh_auto}"
        );
        assert_eq!(
            queue.summary(TaskPageKind::Auto, UiLang::En),
            "3 tasks · 1 pending · 1 queued · 1 failed",
        );
        assert_eq!(
            queue.summary(TaskPageKind::Script, UiLang::Zh),
            "2 个任务 · 1 待处理 · 1 完成",
        );
        assert_eq!(
            queue.summary(TaskPageKind::Script, UiLang::En),
            "2 tasks · 1 pending · 1 done",
        );

        // 五种状态齐全时各分项之和与数字总和一致。
        let mut a_running = task("a-running.wav");
        a_running.page = TaskPageKind::Auto;
        a_running.status = TaskStatus::Processing;
        let mut a_done = task("a-done.wav");
        a_done.page = TaskPageKind::Auto;
        a_done.status = TaskStatus::Done;
        let full = QueueState {
            tasks: vec![
                a_pending.clone(),
                a_queued.clone(),
                a_error.clone(),
                a_running,
                a_done,
            ],
            ..Default::default()
        };
        assert_eq!(
            full.summary(TaskPageKind::Auto, UiLang::Zh),
            "5 个任务 · 1 待处理 · 1 排队中 · 1 进行中 · 1 完成 · 1 失败"
        );
        assert_eq!(
            full.summary(TaskPageKind::Auto, UiLang::En),
            "5 tasks · 1 pending · 1 queued · 1 running · 1 done · 1 failed"
        );
    }

    #[test]
    fn page_summary_empty_page_shows_page_empty_label_not_global_summary() {
        let mut a1 = task("a1.wav");
        a1.page = TaskPageKind::Auto;
        a1.status = TaskStatus::Done;
        let mut s1 = task("s1.wav");
        s1.page = TaskPageKind::Script;
        s1.status = TaskStatus::Done;

        let only_auto = QueueState {
            tasks: vec![a1.clone()],
            ..Default::default()
        };
        assert_eq!(
            only_auto.summary(TaskPageKind::Script, UiLang::Zh),
            "还没有配对任务"
        );
        assert_eq!(
            only_auto.summary(TaskPageKind::Script, UiLang::En),
            "No matched tasks yet"
        );

        let only_script = QueueState {
            tasks: vec![s1],
            ..Default::default()
        };
        assert_eq!(
            only_script.summary(TaskPageKind::Auto, UiLang::Zh),
            "没有自动转写任务"
        );
        assert_eq!(
            only_script.summary(TaskPageKind::Auto, UiLang::En),
            "No auto-transcribe tasks"
        );

        let empty = QueueState::default();
        assert_eq!(empty.summary(TaskPageKind::Auto, UiLang::Zh), "还没有任务");
        assert_eq!(
            empty.summary(TaskPageKind::Script, UiLang::En),
            "No matched tasks yet"
        );
    }
    use super::{
        QueueState, UNDO_WINDOW, UndoKind, assign_queue_positions, clear_needs_confirm,
        expand_dropped_dirs, jumps_to_queue, next_selection, script_target,
        snapshot_before_destructive, split_dropped, stem_key,
    };
    use crate::app::NoticeKind;
    use crate::app::effects::AppCommand;
    use crate::app::task::{Task, TaskModels, TaskPageKind, TaskStatus};
    use crate::ui::Screen;
    use oneasr_core::i18n::UiLang;
    use oneasr_core::{HotwordGroup, HotwordStore, ModelId, settings::Settings};
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    fn task(name: &str) -> Task {
        let mut task = Task::from_path(PathBuf::from(name), "zh");
        task.id = name.to_owned();
        task
    }

    fn queue_record_for(
        id: &str,
        path: &std::path::Path,
        size_bytes: u64,
        duration_secs: Option<f64>,
    ) -> oneasr_core::task::QueueRecord {
        oneasr_core::task::QueueRecord {
            page_kind: None,
            id: id.to_owned(),
            path: path.display().to_string(),
            name: path.file_name().unwrap().to_string_lossy().into_owned(),
            size_bytes,
            duration_secs,
            language: "zh".into(),
            hotword_group: None,
            transcript: None,
            output_file: None,
            status: "pending".into(),
            queue_seq: None,
            asr_model: None,
            aligner_model: None,
            native_timestamps: None,
        }
    }

    #[test]
    fn restore_preserves_missing_source_metadata_and_uses_actual_size_for_existing() {
        use crate::app::task::{DurationState, TaskTestDir};
        let dir = TaskTestDir::new();
        let existing = dir.0.join("existing.wav");
        std::fs::write(&existing, b"0123456789").unwrap();
        let empty = dir.0.join("empty.wav");
        std::fs::write(&empty, b"").unwrap();
        let missing = dir.0.join("missing.wav");
        let missing_no_dur = dir.0.join("missing-no-dur.wav");

        let records = vec![
            queue_record_for("r-existing", &existing, 999, Some(42.0)),
            queue_record_for("r-empty", &empty, 999, None),
            queue_record_for("r-missing", &missing, 4096, Some(87.0)),
            queue_record_for("r-missing-nodur", &missing_no_dur, 2048, None),
        ];
        oneasr_core::task::save_index(&dir.0, &records);

        let mut queue = QueueState::default();
        let settings = Settings::default();
        let fx = oneasr_core::paths::run_with_scoped_data_root(Some(dir.0.clone()), || {
            queue.restore(&settings)
        });

        let ok_row = queue.find_task("r-existing").unwrap();
        assert_eq!(
            ok_row.size_bytes, 10,
            "存在文件以实际大小为准，不用索引里的旧值"
        );
        assert_eq!(ok_row.duration_seconds(), Some(42.0));

        let empty_row = queue.find_task("r-empty").unwrap();
        assert_eq!(empty_row.size_bytes, 0, "合法 0 字节文件大小是 0");

        let gone = queue.find_task("r-missing").unwrap();
        assert_eq!(gone.size_bytes, 4096, "缺失源文件必须保留索引里记录的大小");
        assert_eq!(
            gone.duration_seconds(),
            Some(87.0),
            "缺失源文件保留记录时长"
        );
        assert_eq!(gone.duration, DurationState::Known(87.0));

        let gone_no_dur = queue.find_task("r-missing-nodur").unwrap();
        assert_eq!(gone_no_dur.size_bytes, 2048);
        assert!(
            fx.commands.iter().all(|cmd| !matches!(
                cmd,
                AppCommand::ProbeDuration { id, .. } if id == "r-missing-nodur" || id == "r-missing"
            )),
            "缺失源文件不能派发时长探测命令"
        );
    }

    #[test]
    fn save_ready_scripts_respects_readonly_no_path_and_srt_mismatch_boundaries() {
        use crate::app::task::{StagedTranscript, TaskTestDir};
        let dir = TaskTestDir::new();

        let txt_path = dir.0.join("plain.txt");
        std::fs::write(&txt_path, "hello").unwrap();
        let t = oneasr_core::transcript::read_transcript(&txt_path).unwrap();
        let mut plain = task("a.wav");
        plain.id = "a".into();
        plain.transcript = Some(StagedTranscript::from_core_with_language(
            &t,
            Some(txt_path.clone()),
            "zh",
        ));
        plain.script_mut().unwrap().set_text("changed hello".into());

        let vtt_path = dir.0.join("sub.vtt");
        std::fs::write(&vtt_path, "WEBVTT\n\n00:00:01.000 --> 00:00:02.000\nhi\n").unwrap();
        let v = oneasr_core::transcript::read_transcript(&vtt_path).unwrap();
        let mut vtt = task("b.wav");
        vtt.id = "b".into();
        vtt.transcript = Some(StagedTranscript::from_core_with_language(
            &v,
            Some(vtt_path.clone()),
            "zh",
        ));
        vtt.script_mut().unwrap().set_text("changed vtt".into());

        let srt_path = dir.0.join("sub.srt");
        let srt_orig = "1\r\n00:00:00,000 --> 00:00:01,000\r\nhello\r\n";
        std::fs::write(&srt_path, srt_orig).unwrap();
        let s = oneasr_core::transcript::read_transcript(&srt_path).unwrap();
        let mut srt = task("c.wav");
        srt.id = "c".into();
        srt.transcript = Some(StagedTranscript::from_core_with_language(
            &s,
            Some(srt_path.clone()),
            "zh",
        ));
        srt.script_mut()
            .unwrap()
            .set_text("line one\nline two".into());

        let mut no_path = task("d.wav");
        no_path.id = "d".into();
        let mut staged_no_path = StagedTranscript::from_core_with_language(&t, None, "zh");
        staged_no_path.set_text("in memory only".into());
        no_path.transcript = Some(staged_no_path);

        let mut queue = QueueState {
            tasks: vec![plain, vtt, srt, no_path],
            ..Default::default()
        };
        let ids = vec![
            "a".to_owned(),
            "b".to_owned(),
            "c".to_owned(),
            "d".to_owned(),
        ];
        let saved = queue
            .save_ready_scripts(&ids)
            .expect("ready save skips non-writable rows");
        assert_eq!(saved, 1, "只有可回写、非脏以外的普通 txt 被写回");
        assert_eq!(std::fs::read_to_string(&txt_path).unwrap(), "changed hello");
        assert_eq!(
            std::fs::read_to_string(&vtt_path).unwrap(),
            "WEBVTT\n\n00:00:01.000 --> 00:00:02.000\nhi\n"
        );
        assert_eq!(std::fs::read_to_string(&srt_path).unwrap(), srt_orig);
        assert!(
            queue.find_task("c").unwrap().script().unwrap().dirty(),
            "SRT 行数不匹配保留内存脏改动"
        );
        assert!(queue.find_task("d").unwrap().script().unwrap().dirty());

        let fx_manual = queue.save_transcript("d");
        assert!(fx_manual.notice.is_some(), "无源路径文稿手动保存如实报错");

        // SRT 行数改回一致后可安全回写，且保留原时间码。
        queue
            .find_task_mut("c")
            .unwrap()
            .script_mut()
            .unwrap()
            .set_text("hello fixed".into());
        assert_eq!(queue.save_ready_scripts(&["c".into()]).unwrap(), 1);
        let after_srt = std::fs::read_to_string(&srt_path).unwrap();
        assert!(
            after_srt.contains("00:00:00,000 --> 00:00:01,000"),
            "{after_srt}"
        );
        assert!(after_srt.contains("hello fixed"), "{after_srt}");
    }

    #[test]
    fn queue_item_sizes_cache_reuses_until_len_changes() {
        let mut q = QueueState {
            tasks: vec![task("a.wav"), task("b.wav")],
            ..Default::default()
        };
        let first = q.item_sizes_for(crate::app::task::TaskPageKind::Auto);
        assert_eq!(first.len(), 2);
        assert!(first.iter().all(|s| f32::from(s.height) == 56.0));
        let again = q.item_sizes_for(crate::app::task::TaskPageKind::Auto);
        assert!(
            std::rc::Rc::ptr_eq(&first, &again),
            "len 未变时必须复用同一 Rc"
        );
        q.tasks.push(task("c.wav"));
        let grown = q.item_sizes_for(crate::app::task::TaskPageKind::Auto);
        assert_eq!(grown.len(), 3, "len 变化后必须按新长度重建");
        assert!(!std::rc::Rc::ptr_eq(&first, &grown));
    }

    #[test]
    fn queue_item_sizes_tail_is_its_own_cache_key() {
        use crate::app::task::TaskPageKind;

        let q = QueueState {
            tasks: vec![task("a.wav"), task("b.wav")],
            ..Default::default()
        };
        let plain = q.item_sizes_for(TaskPageKind::Auto);
        let tailed = q.item_sizes_with_tail(TaskPageKind::Auto, true);
        assert_eq!(tailed.len(), plain.len() + 1);
        assert_eq!(f32::from(tailed[2].height), super::BATCH_BAR_CLEARANCE);
        assert!(!std::rc::Rc::ptr_eq(&plain, &tailed));
        let tailed_again = q.item_sizes_with_tail(TaskPageKind::Auto, true);
        assert!(
            std::rc::Rc::ptr_eq(&tailed, &tailed_again),
            "尾留白开关没变时必须复用同一 Rc"
        );
        // 单槽缓存：插过带尾的表之后，无尾调用要按自己的键重建，长度仍是任务数。
        let plain_again = q.item_sizes_for(TaskPageKind::Auto);
        assert_eq!(plain_again.len(), 2);
        assert!(plain_again.iter().all(|s| f32::from(s.height) == 56.0));
        let plain_third = q.item_sizes_for(TaskPageKind::Auto);
        assert!(std::rc::Rc::ptr_eq(&plain_again, &plain_third));

        let empty = QueueState::default();
        assert!(
            empty
                .item_sizes_with_tail(TaskPageKind::Auto, true)
                .is_empty(),
            "空列表没有末行，不追加留白"
        );
    }

    #[test]
    fn queue_records_carry_the_models_the_task_started_with() {
        let mut queue = QueueState::default();
        let mut started = task("a.wav");
        started.models = Some(TaskModels {
            asr: ModelId::Qwen3Asr17B,
            aligner: ModelId::OmniAsrCtc300M,
            native_timestamps: false,
        });
        queue.tasks.push(started);

        let record = queue.records().pop().expect("one record");
        assert_eq!(
            record.asr_model.as_deref(),
            Some(ModelId::Qwen3Asr17B.as_str())
        );
        assert_eq!(
            record.aligner_model.as_deref(),
            Some(ModelId::OmniAsrCtc300M.as_str())
        );
        assert_eq!(record.native_timestamps, Some(false));
    }

    #[test]
    fn assign_queue_positions_follows_the_list_order() {
        let mut tasks = vec![task("a.wav"), task("b.wav"), task("c.wav")];

        tasks[1].status = TaskStatus::Queued;
        tasks[1].queue_seq = Some(9);
        assign_queue_positions(&mut tasks, false);
        assert_eq!(
            tasks.iter().map(|t| t.queue_seq).collect::<Vec<_>>(),
            vec![Some(0), Some(1), Some(2)]
        );

        tasks[0].queue_seq = None;
        assign_queue_positions(&mut tasks, true);
        assert!(tasks.iter().all(|t| t.status == TaskStatus::Queued));
    }

    #[test]
    fn adding_files_jumps_to_queue_outside_task_pages() {
        assert!(!jumps_to_queue(Screen::Transcript, 1));
        for screen in [
            Screen::Hotwords,
            Screen::Stats,
            Screen::History,
            Screen::Settings,
        ] {
            assert!(
                jumps_to_queue(screen, 1),
                "{} 屏拖入文件后没有回队列",
                screen.nav_label()
            );
        }
        assert!(!jumps_to_queue(Screen::Queue, 1), "队列屏不该跳");
        assert!(!jumps_to_queue(Screen::Stats, 0), "一个都没加进来不该跳");
    }

    #[test]
    fn destructive_snapshot_keeps_order_and_selection() {
        let tasks = vec![task("a.wav"), task("b.wav"), task("c.wav")];
        let (kept, selected, undo) = snapshot_before_destructive(
            tasks,
            Some("b.wav".into()),
            Some("b.wav"),
            Instant::now(),
            UndoKind::Remove,
        );
        assert_eq!(
            kept.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            vec!["a.wav", "c.wav"]
        );
        assert_eq!(selected.as_deref(), Some("a.wav"));
        assert_eq!(undo.removed, 1);
        assert_eq!(undo.kind, UndoKind::Remove);

        let mut restored = kept;
        let mut sel = selected;
        undo.restore(&mut restored, &mut sel);
        assert_eq!(
            restored.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            vec!["a.wav", "b.wav", "c.wav"]
        );
        assert_eq!(sel.as_deref(), Some("b.wav"), "撤销后选中行也要回来");
    }

    #[test]
    fn clear_snapshot_restores_everything_and_expires() {
        let tasks = vec![task("a.wav"), task("b.wav")];
        let now = Instant::now();
        let (kept, selected, undo) =
            snapshot_before_destructive(tasks, Some("b.wav".into()), None, now, UndoKind::Clear);
        assert!(kept.is_empty());
        assert_eq!(selected, None);
        assert_eq!(undo.removed, 2);
        assert_eq!(undo.kind, UndoKind::Clear);
        assert!(undo.live(now + Duration::from_secs(4)));
        assert!(!undo.live(now + UNDO_WINDOW));

        let mut restored = kept;
        let mut sel = selected;
        undo.restore(&mut restored, &mut sel);
        assert_eq!(restored.len(), 2);
        assert_eq!(sel.as_deref(), Some("b.wav"));
    }

    #[test]
    fn media_alone_brings_no_script() {
        let (media, scripts) = split_dropped(&[PathBuf::from("/m/会议录音.wav")]);
        assert_eq!(media.len(), 1);
        assert!(scripts.is_empty(), "只拖媒体时不该有文稿入列");
    }

    #[test]
    fn media_and_script_dropped_together_are_separated() {
        let (media, scripts) =
            split_dropped(&[PathBuf::from("/m/a.wav"), PathBuf::from("/m/a.txt")]);
        assert_eq!(media, vec![PathBuf::from("/m/a.wav")]);
        assert_eq!(scripts, vec![PathBuf::from("/m/a.txt")]);
    }

    #[test]
    fn script_pairs_only_with_a_queue_row() {
        let rows = vec![(PathBuf::from("/m/a.wav"), false)];
        assert_eq!(
            script_target(&rows, std::path::Path::new("/m/a.txt")),
            Some(0)
        );

        let other = vec![(PathBuf::from("/m/b.wav"), false)];
        assert_eq!(
            script_target(&other, std::path::Path::new("/m/a.txt")),
            None
        );

        let taken = vec![(PathBuf::from("/m/a.wav"), true)];
        assert_eq!(
            script_target(&taken, std::path::Path::new("/m/a.txt")),
            None
        );
    }

    #[test]
    fn stem_key_ignores_case() {
        assert_eq!(
            stem_key(std::path::Path::new("/m/A.TXT")).as_deref(),
            Some("a")
        );
    }

    #[test]
    fn clear_asks_first_only_when_a_run_would_be_interrupted() {
        let mut rows = vec![task("a.wav")];
        assert!(!clear_needs_confirm(&rows), "全是待处理时不该多问一句");
        rows[0].status = TaskStatus::Done;
        assert!(!clear_needs_confirm(&rows));
        rows[0].status = TaskStatus::Queued;
        assert!(clear_needs_confirm(&rows), "排队中的行也会被清掉，必须确认");
        rows[0].status = TaskStatus::Processing;
        assert!(clear_needs_confirm(&rows));
    }

    #[test]
    fn dropped_folders_expand_recursively_and_ignore_other_files() {
        let root = std::env::temp_dir().join(format!("oneasr-drop-{}", std::process::id()));
        let nested = root.join("nested");
        std::fs::create_dir_all(&nested).expect("temp dir");
        let media = root.join("a.wav");
        let script = nested.join("a.txt");
        let other = nested.join("notes.md");
        std::fs::write(&media, b"x").expect("write media");
        std::fs::write(&script, "台词").expect("write script");
        std::fs::write(&other, "x").expect("write other");

        let out = expand_dropped_dirs(vec![root.clone()]);
        let _ = std::fs::remove_dir_all(&root);

        assert_eq!(out.len(), 2, "只应留下媒体与文稿：{out:?}");
        assert!(out.contains(&media));
        assert!(out.contains(&script));
    }

    #[test]
    fn an_undo_snapshot_never_restores_a_running_row() {
        let mut running = task("a.wav");
        running.status = TaskStatus::Processing;
        running.queue_seq = Some(3);

        let (_, _, undo) =
            snapshot_before_destructive(vec![running], None, None, Instant::now(), UndoKind::Clear);
        assert_eq!(undo.tasks.len(), 1);
        assert_eq!(
            undo.tasks[0].status,
            TaskStatus::Pending,
            "撤销不能复原出一行「处理中」——那时已经没有任务在跑了"
        );
        assert_eq!(undo.tasks[0].queue_seq, None);
    }

    #[test]
    fn keyboard_selection_wraps_and_handles_empty() {
        assert_eq!(next_selection(None, 3, 1), Some(0));
        assert_eq!(next_selection(None, 3, -1), Some(2));
        assert_eq!(next_selection(Some(0), 3, 1), Some(1));
        assert_eq!(next_selection(Some(2), 3, 1), Some(0));
        assert_eq!(next_selection(Some(0), 3, -1), Some(2));
        assert_eq!(next_selection(Some(1), 0, 1), None);
    }

    #[test]
    fn cross_page_clear_all_arms_first_then_stops_only_removed_running() {
        let mut q = QueueState::default();
        let mut row = task("a.wav");
        row.status = TaskStatus::Processing;
        q.tasks.push(row);

        let t0 = Instant::now();
        let first = q.clear_all(t0);
        assert_eq!(
            q.tasks().len(),
            1,
            "首次点击运行中的清空只提示确认，不直接清"
        );
        assert!(q.clear_armed_for(t0 + Duration::from_secs(1), None));
        assert_eq!(
            first.notice.as_ref().map(|n| n.kind),
            Some(NoticeKind::Warn)
        );

        let second = q.clear_all(t0 + Duration::from_secs(1));
        assert!(q.tasks().is_empty());
        assert!(
            matches!(second.commands.as_slice(), [AppCommand::StopTask(id)] if id == "a.wav"),
            "整表清空也只定点停被清走的运行行，不发全局 HaltRun"
        );

        let mut q2 = QueueState::default();
        let mut queued = task("b.wav");
        queued.status = TaskStatus::Queued;
        queued.queue_seq = Some(1);
        q2.tasks.push(queued);
        let _ = q2.clear_all(t0);
        let _ = q2.clear_all(t0 + Duration::from_secs(1));
        let _ = q2.undo_last(t0 + Duration::from_secs(2), None);
        assert_eq!(q2.tasks().len(), 1);
        assert_eq!(q2.tasks()[0].status, TaskStatus::Pending);
        assert_eq!(q2.tasks()[0].queue_seq, None);
    }

    #[test]
    fn queue_state_set_language_clears_incompatible_hotword_binding() {
        let store = HotwordStore {
            groups: vec![HotwordGroup {
                id: "zh-only".into(),
                name: "中文".into(),
                words: "一".into(),
                language: "zh".into(),
            }],
            ..Default::default()
        };
        let mut q = QueueState::default();
        let mut row = task("a.wav");
        row.language = "zh".into();
        row.hotword_group = Some("zh-only".into());
        q.tasks.push(row);

        q.set_language("a.wav", "en", oneasr_core::ModelId::Qwen3Asr06B, &store);
        assert_eq!(q.tasks()[0].hotword_group, None);
    }

    #[test]
    fn page_restore_preserves_missing_scripts_and_migrates_old_records() {
        use super::{QueuePageKind as Stored, restored_page};
        use TaskPageKind::{Auto, Script};
        assert_eq!(restored_page(Some(Stored::Script), false, false), Script);
        assert_eq!(restored_page(Some(Stored::Script), true, false), Script);
        assert_eq!(restored_page(Some(Stored::Auto), true, false), Auto);
        assert_eq!(restored_page(Some(Stored::Auto), true, true), Script);
        assert_eq!(restored_page(None, false, false), Auto);
        assert_eq!(restored_page(None, true, false), Script);
        assert_eq!(restored_page(None, true, true), Script);
    }

    #[test]
    fn page_media_first_pairs_later_by_stem() {
        let dir = crate::app::task::TaskTestDir::new();
        let a = dir.0.join("a.wav");
        let b = dir.0.join("b.wav");
        let script = dir.0.join("B.ass");
        std::fs::write(&a, b"a").unwrap();
        std::fs::write(&b, b"b").unwrap();
        std::fs::write(
            &script,
            "[Events]\nDialogue: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,words",
        )
        .unwrap();
        let mut q = QueueState::default();
        let settings = Settings::default();
        let store = HotwordStore::default();
        q.add_paths(vec![a.clone()], &settings, &store, Screen::Queue);
        let fx = q.add_paths(vec![a.clone(), a, b], &settings, &store, Screen::Transcript);
        assert_eq!(q.tasks.len(), 3);
        assert_eq!(q.view_indices(TaskPageKind::Script), vec![1, 2]);
        assert!(!q.tasks[1].has_script());
        assert!(!fx.jump_to_queue);
        assert_eq!(fx.scroll_match_to, Some(0));
        assert_eq!(q.match_selected_id(), Some(q.tasks[1].id.as_str()));
        let records = q.records();
        assert_eq!(records[0].page_kind, Some(super::QueuePageKind::Auto));
        assert_eq!(records[1].page_kind, Some(super::QueuePageKind::Script));
        q.add_paths(vec![script], &settings, &store, Screen::Transcript);
        assert!(!q.tasks[0].has_script() && !q.tasks[1].has_script());
        assert!(q.tasks[2].has_script());
        assert_eq!(q.match_selected_id(), Some(q.tasks[2].id.as_str()));
    }

    #[test]
    fn match_pairs_subtitles_by_stem() {
        let dir = crate::app::task::TaskTestDir::new();
        let mut paths = Vec::new();
        for (file, text) in [
            ("a.wav", "stub"),
            ("b.wav", "stub"),
            ("c.wav", "stub"),
            (
                "b.ass",
                "[Events]\nDialogue: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,second",
            ),
            ("a.vtt", "WEBVTT\n\n00:00:01.000 --> 00:00:02.000\nfirst\n"),
        ] {
            let path = dir.0.join(file);
            std::fs::write(&path, text).unwrap();
            paths.push(path);
        }
        let mut q = QueueState::default();
        q.add_paths(
            paths,
            &Settings::default(),
            &HotwordStore::default(),
            Screen::Transcript,
        );
        assert_eq!(q.view_indices(TaskPageKind::Script), vec![0, 1, 2]);
        assert_eq!(q.tasks[0].script().unwrap().text(), "first");
        assert_eq!(q.tasks[1].script().unwrap().text(), "second");
        assert!(!q.tasks[2].has_script());
    }

    #[test]
    fn queue_ignores_dropped_scripts() {
        let dir = crate::app::task::TaskTestDir::new();
        let media = dir.0.join("clip.wav");
        let script = dir.0.join("clip.txt");
        std::fs::write(&media, b"stub").unwrap();
        std::fs::write(&script, "words").unwrap();
        let mut q = QueueState::default();
        let settings = Settings::default();
        let store = HotwordStore::default();
        let fx = q.add_paths(
            vec![media, script.clone()],
            &settings,
            &store,
            Screen::Queue,
        );
        assert_eq!(q.tasks.len(), 1);
        assert_eq!(q.tasks[0].page_kind(), TaskPageKind::Auto);
        assert!(!q.tasks[0].has_script());
        assert!(!fx.jump_to_transcript);
        let mixed = fx.notice.as_ref().expect("混入文稿时不能静默吞掉提示");
        assert_eq!(mixed.kind, NoticeKind::Warn, "跳过文稿必须是警告");
        assert_eq!(
            mixed.text,
            crate::i18n::t(crate::i18n::L::QUEUE_MEDIA_ONLY_NOTICE)
        );
        let fx = q.add_paths(vec![script], &settings, &store, Screen::Queue);
        assert_eq!(q.tasks.len(), 1);
        assert!(!q.tasks[0].has_script());
        assert!(!fx.jump_to_transcript);
        let notice = fx.notice.unwrap();
        assert_eq!(notice.kind, NoticeKind::Warn);
        assert_eq!(
            notice.text,
            crate::i18n::t(crate::i18n::L::QUEUE_MEDIA_ONLY_NOTICE)
        );
    }

    #[test]
    fn queue_drop_error_is_not_overwritten_by_added_info() {
        let dir = crate::app::task::TaskTestDir::new();
        let media = dir.0.join("clip.wav");
        let orphan_script = dir.0.join("orphan.txt");
        std::fs::write(&media, b"stub").unwrap();
        std::fs::write(&orphan_script, "words").unwrap();
        let mut q = QueueState::default();
        let fx = q.add_paths(
            vec![media, orphan_script],
            &Settings::default(),
            &HotwordStore::default(),
            Screen::Transcript,
        );
        assert_eq!(q.tasks.len(), 1);
        let notice = fx.notice.expect("缺配对媒体应报错");
        assert_eq!(notice.kind, NoticeKind::Error);
        assert_eq!(notice.text, crate::i18n::t(crate::i18n::L::SCRIPT_NO_MEDIA));
    }

    #[test]
    fn queue_state_add_paths_pairs_matching_script_and_emits_probe() {
        let dir = std::env::temp_dir().join(format!("oneasr-qstate-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let media = dir.join("clip.wav");
        let script = dir.join("clip.txt");
        std::fs::write(&media, b"stub").expect("media");
        std::fs::write(&script, "第一句\n第二句\n").expect("script");

        let mut q = QueueState::default();
        let fx = q.add_paths(
            vec![media.clone(), script.clone()],
            &Settings::default(),
            &HotwordStore::default(),
            Screen::Transcript,
        );
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(q.tasks().len(), 1);
        assert_eq!(
            q.tasks()[0].script().map(|s| s.line_count()),
            Some(2),
            "同名文稿应自动挂接"
        );
        assert!(!fx.jump_to_queue, "成对挂上文稿后不应跳回自动页");
        assert!(!fx.jump_to_transcript);
        assert_eq!(
            q.match_selected_id(),
            Some(q.tasks()[0].id.as_str()),
            "匹配页选中应停在刚挂上文稿的任务上"
        );
        assert!(fx.save_queue);
        assert!(matches!(
            fx.commands.as_slice(),
            [AppCommand::ProbeDuration { .. }]
        ));
    }

    #[test]
    fn single_remove_undo_sanitizes_queued_preserves_running_and_saves_index() {
        let t0 = Instant::now();
        let mut q = QueueState::default();
        let mut a = task("a.wav");
        a.status = TaskStatus::Processing;
        let mut b = task("b.wav");
        b.status = TaskStatus::Queued;
        b.queue_seq = Some(1);
        let c = task("c.wav");
        q.tasks = vec![a, b, c];

        let _ = q.remove_task("c.wav", t0);
        q.tasks[0].status = TaskStatus::Done;
        q.tasks[1].status = TaskStatus::Done;
        let fx = q.undo_last(t0 + Duration::from_secs(1), None);
        assert!(fx.save_queue, "撤销后必须写回 index.json");
        assert!(
            q.tasks()
                .iter()
                .all(|row| !matches!(row.status, TaskStatus::Processing | TaskStatus::Queued)),
            "空闲时撤销不得恢复出悬空 Processing 或 Queued 行"
        );

        let mut q2 = QueueState {
            tasks: vec![task("a.wav"), task("b.wav")],
            ..Default::default()
        };
        let _ = q2.remove_task("b.wav", t0);
        q2.tasks[0].status = TaskStatus::Processing;
        let _ = q2.undo_last(t0 + Duration::from_secs(1), Some("a.wav"));
        assert_eq!(
            q2.find_task("a.wav").map(|t| t.status),
            Some(TaskStatus::Processing),
            "正在执行的任务不得被撤销打回 Pending"
        );
        assert!(q2.find_task("b.wav").is_some(), "被删的 B 仍应恢复回来");
    }

    #[test]
    fn cross_page_remove_script_undo_keeps_other_rows_progress() {
        let t0 = Instant::now();
        let mut q = QueueState::default();
        let mut a = task("a.wav");
        a.status = TaskStatus::Processing;
        let mut b = task("b.wav");
        b.page = crate::app::task::TaskPageKind::Script;
        b.transcript = Some(crate::app::task::StagedTranscript::from_core(
            &oneasr_core::transcript::Transcript {
                text: "测试".into(),
                kind: oneasr_core::transcript::TranscriptKind::Plain,
                original: "测试".into(),
                encoding: None,
            },
            None,
        ));
        q.tasks = vec![a, b];

        let rm_fx = q.remove_transcript("b.wav", t0);
        assert!(rm_fx.save_queue, "移除文稿应持久化队列");
        q.tasks[0].status = TaskStatus::Done;

        let undo_fx = q.undo_last(t0 + Duration::from_secs(1), None);
        assert!(undo_fx.save_queue);
        assert!(
            q.find_task("b.wav").is_some_and(|t| t.has_script()),
            "撤销应把文稿还给被改的那一行"
        );
        assert_eq!(
            q.find_task("a.wav").map(|t| t.status),
            Some(TaskStatus::Done),
            "撤销只还文稿，另一行期间的完成进度必须保留（也不得复活僵尸 Processing）"
        );
    }

    fn scripted(name: &str) -> Task {
        let mut task = task(name);
        task.page = crate::app::task::TaskPageKind::Script;
        task.transcript = Some(crate::app::task::StagedTranscript::from_core(
            &oneasr_core::transcript::Transcript {
                text: "台词".into(),
                kind: oneasr_core::transcript::TranscriptKind::Plain,
                original: "台词".into(),
                encoding: None,
            },
            None,
        ));
        task
    }

    #[test]
    fn selections_are_independent_per_page() {
        let mut q = QueueState {
            tasks: vec![
                task("a.wav"),
                scripted("b.wav"),
                task("c.wav"),
                scripted("d.wav"),
            ],
            ..Default::default()
        };
        q.select("a.wav");
        q.select_match("b.wav");
        assert_eq!(q.selected_id(), Some("a.wav"));
        assert_eq!(q.match_selected_id(), Some("b.wav"));

        // 匹配页步进只在匹配任务里打转，自动页移动只在自动任务里走。
        assert_eq!(q.move_selection(TaskPageKind::Script, 1), Some(1));
        assert_eq!(q.match_selected_id(), Some("d.wav"));
        assert_eq!(
            q.move_selection(TaskPageKind::Script, 1),
            Some(0),
            "匹配页视图内环绕"
        );
        assert_eq!(q.match_selected_id(), Some("b.wav"));
        assert_eq!(q.selected_id(), Some("a.wav"), "匹配页移动不该动自动页选中");

        assert_eq!(q.move_selection(TaskPageKind::Auto, 1), Some(1));
        assert_eq!(q.selected_id(), Some("c.wav"));
        assert_eq!(
            q.match_selected_id(),
            Some("b.wav"),
            "自动页移动不该动匹配页选中"
        );

        // 自动页选中一条带文稿的任务时，匹配页选中跟到同一条（回看落点一致）。
        q.select("d.wav");
        assert_eq!(q.match_selected_id(), Some("d.wav"));
    }

    #[test]
    fn clear_page_only_removes_that_page_and_undo_restores_both_selections() {
        let t0 = Instant::now();
        let mut q = QueueState {
            tasks: vec![
                task("a.wav"),
                scripted("b.wav"),
                task("c.wav"),
                scripted("d.wav"),
            ],
            ..Default::default()
        };
        q.select("a.wav");
        q.select_match("b.wav");

        let _ = q.clear_page(t0, TaskPageKind::Script);
        assert_eq!(
            q.tasks().iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            vec!["a.wav", "c.wav"],
            "按页清空只动本页任务"
        );
        assert_eq!(
            q.selected_id(),
            Some("a.wav"),
            "自动页选中不应被匹配页清空影响"
        );
        assert_eq!(q.match_selected_id(), None, "匹配任务清空后该页无选中");

        let _ = q.undo_last(t0 + Duration::from_secs(1), None);
        assert_eq!(q.tasks().len(), 4, "撤销应整表恢复");
        assert_eq!(q.selected_id(), Some("a.wav"));
        assert_eq!(
            q.match_selected_id(),
            Some("b.wav"),
            "撤销后匹配页选中也要回来"
        );
    }

    #[test]
    fn apply_language_to_all_stays_on_the_source_page() {
        let mut a = task("a.wav");
        a.language = "zh".into();
        let mut b = scripted("b.wav");
        b.language = "zh".into();
        let mut c = task("c.wav");
        c.language = "en".into();
        let mut q = QueueState {
            tasks: vec![a, b, c],
            ..Default::default()
        };

        q.apply_language_to_all(
            "a.wav",
            oneasr_core::ModelId::Qwen3Asr06B,
            &HotwordStore::default(),
        );
        assert_eq!(q.tasks()[2].language, "zh", "同页兄弟行应被改");
        assert_eq!(
            q.tasks()[1].language,
            "zh",
            "另一页的行保持原样（这里是巧合同值）"
        );

        // 换一个可区分的源语言再验：匹配页的改动不该碰自动页。
        q.tasks[1].language = "ja".into();
        q.tasks[2].language = "en".into();
        q.apply_language_to_all(
            "b.wav",
            oneasr_core::ModelId::Qwen3Asr06B,
            &HotwordStore::default(),
        );
        assert_eq!(
            q.tasks()[2].language,
            "en",
            "匹配页应用全部不应改到自动页行"
        );
        assert_eq!(q.tasks()[0].language, "zh");
    }

    #[test]
    fn set_language_and_apply_to_all_refresh_staged_measurement() {
        // 纯数字文稿的计量只靠任务语言兜底：队列层改语言必须把已缓存的
        // 量尺/单位数一起刷新，否则列头与预算会停在旧任务语言上。
        let numeric = |name: &str, language: &str| {
            let mut t = task(name);
            t.language = language.into();
            t.page = crate::app::task::TaskPageKind::Script;
            t.transcript = Some(crate::app::task::StagedTranscript::from_core_with_language(
                &oneasr_core::transcript::Transcript {
                    text: "2025 1500".into(),
                    kind: oneasr_core::transcript::TranscriptKind::Plain,
                    original: "2025 1500".into(),
                    encoding: None,
                },
                None,
                language,
            ));
            t
        };
        let mut q = QueueState {
            tasks: vec![numeric("a.wav", "zh"), numeric("b.wav", "zh")],
            ..Default::default()
        };
        let store = HotwordStore::default();
        let asr = oneasr_core::ModelId::Qwen3Asr06B;

        q.set_language("a.wav", "en", asr, &store);
        let a = q.find_task("a.wav").expect("a");
        assert_eq!(a.language, "en");
        let a_script = a.script().expect("script");
        assert_eq!(a_script.measure_language(), "en");
        assert!(!a_script.is_char_based(), "set_language 后应按词计");

        // b 还是 zh；源行 a（已挂文稿、同页）应用全部时兄弟行的缓存也要刷新。
        q.apply_language_to_all("a.wav", asr, &store);
        let b = q.find_task("b.wav").expect("b");
        assert_eq!(b.language, "en");
        let b_script = b.script().expect("script");
        assert_eq!(b_script.measure_language(), "en");
        assert!(
            !b_script.is_char_based(),
            "apply_language_to_all 后应按词计"
        );
    }

    #[test]
    fn bump_task_id_counter_prevents_collision_with_restored_ids() {
        crate::app::task::bump_task_id_counter("t900000");
        let fresh = Task::from_path(PathBuf::from("fresh.wav"), "zh");
        let n: u64 = fresh
            .id
            .strip_prefix('t')
            .and_then(|s| s.parse().ok())
            .expect("tN id");
        assert!(
            n > 900000,
            "新建任务 ID 必须高于已恢复的最大编号，实际 {}",
            fresh.id
        );
    }

    #[test]
    fn cross_page_clear_auto_sends_only_stop_for_its_running_row() {
        let t0 = Instant::now();
        let mut running = task("a.wav");
        running.status = TaskStatus::Processing;
        let mut script_q = scripted("b.wav");
        script_q.status = TaskStatus::Queued;
        script_q.queue_seq = Some(7);
        let mut auto_q = task("c.wav");
        auto_q.status = TaskStatus::Queued;
        auto_q.queue_seq = Some(8);
        let mut q = QueueState {
            tasks: vec![running, script_q, auto_q],
            ..Default::default()
        };

        let _ = q.clear_page(t0, TaskPageKind::Auto);
        assert_eq!(q.tasks().len(), 3, "首次点击先确认，不直接清");
        let fx = q.clear_page(t0 + Duration::from_secs(1), TaskPageKind::Auto);
        assert_eq!(
            q.tasks().iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            vec!["b.wav"],
            "按自动页清空只清自动任务"
        );
        assert!(
            matches!(fx.commands.as_slice(), [AppCommand::StopTask(id)] if id == "a.wav"),
            "只应定点停掉被清走的本页运行行"
        );
        let b = &q.tasks()[0];
        assert_eq!(b.status, TaskStatus::Queued, "另一页排队行不应被动");
        assert_eq!(b.queue_seq, Some(7), "另一页排队顺序必须原样保留");
    }

    #[test]
    fn cross_page_clear_script_never_halts_auto_run() {
        let t0 = Instant::now();
        let mut running = task("a.wav");
        running.status = TaskStatus::Processing;
        let mut auto_q = task("c.wav");
        auto_q.status = TaskStatus::Queued;
        auto_q.queue_seq = Some(3);
        let mut script_q = scripted("b.wav");
        script_q.status = TaskStatus::Queued;
        script_q.queue_seq = Some(1);
        let mut q = QueueState {
            tasks: vec![running, script_q, auto_q],
            ..Default::default()
        };

        let _ = q.clear_page(t0, TaskPageKind::Script);
        let fx = q.clear_page(t0 + Duration::from_secs(1), TaskPageKind::Script);
        assert_eq!(
            q.tasks().iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            vec!["a.wav", "c.wav"]
        );
        assert!(
            fx.commands.is_empty(),
            "清文稿页不该发出任何停跑命令，无关页的任务还在跑"
        );
        assert_eq!(
            q.find_task("a.wav").map(|t| t.status),
            Some(TaskStatus::Processing),
            "自动页正在跑的行不该被文稿页清空误停"
        );
        assert_eq!(
            q.find_task("c.wav").map(|t| (t.status, t.queue_seq)),
            Some((TaskStatus::Queued, Some(3))),
            "自动页排队行与顺序必须原样保留"
        );
    }

    #[test]
    fn cross_page_clear_confirm_is_bound_to_its_page() {
        let t0 = Instant::now();
        let mut running = task("a.wav");
        running.status = TaskStatus::Processing;
        let mut script_q = scripted("s.wav");
        script_q.status = TaskStatus::Queued;
        script_q.queue_seq = Some(1);
        let mut q = QueueState {
            tasks: vec![running, script_q],
            ..Default::default()
        };

        let _ = q.clear_page(t0, TaskPageKind::Auto);
        assert_eq!(q.tasks().len(), 2, "自动页首次点击先确认");
        let _ = q.clear_page(t0 + Duration::from_secs(1), TaskPageKind::Script);
        assert_eq!(
            q.tasks().len(),
            2,
            "自动页的确认不能被文稿页借走直接清文稿页"
        );
        let fx = q.clear_page(t0 + Duration::from_secs(2), TaskPageKind::Script);
        assert_eq!(
            q.tasks().iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            vec!["a.wav"],
            "文稿页第二次点击才清本页"
        );
        assert!(
            fx.commands.is_empty(),
            "关 running 行在自动页，文稿页清空不该停它"
        );
        assert_eq!(
            q.find_task("a.wav").map(|t| t.status),
            Some(TaskStatus::Processing)
        );
    }

    #[test]
    fn cross_page_undo_preserves_other_progress_additions_and_selection() {
        let t0 = Instant::now();
        let mut a = task("a.wav");
        a.status = TaskStatus::Processing;
        let mut b = scripted("b.wav");
        b.status = TaskStatus::Queued;
        b.queue_seq = Some(7);
        let c = task("c.wav");
        let d = scripted("d.wav");
        let mut q = QueueState {
            tasks: vec![a, b, c, d],
            ..Default::default()
        };
        q.select("a.wav");
        q.select_match("b.wav");

        let _ = q.clear_page(t0, TaskPageKind::Script);
        let _ = q.clear_page(t0 + Duration::from_secs(1), TaskPageKind::Script);
        assert_eq!(
            q.tasks().iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            vec!["a.wav", "c.wav"]
        );

        // 交错：另一页继续跑出进度、排上队，用户新增行并改了两页选中。
        q.tasks[0].status = TaskStatus::Done;
        q.tasks[1].status = TaskStatus::Queued;
        q.tasks[1].queue_seq = Some(9);
        q.tasks.push(task("e.wav"));
        q.tasks.push(scripted("f.wav"));
        q.select("e.wav");
        q.select_match("f.wav");

        let _ = q.undo_last(t0 + Duration::from_secs(2), None);
        assert_eq!(
            q.tasks().iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            vec!["a.wav", "b.wav", "c.wav", "d.wav", "e.wav", "f.wav"],
            "撤销只把被删行插回原位，不吞掉期间新增的行"
        );
        assert_eq!(
            q.find_task("a.wav").map(|t| t.status),
            Some(TaskStatus::Done),
            "另一页的新进度不能被撤销回退"
        );
        assert_eq!(
            q.find_task("c.wav").map(|t| (t.status, t.queue_seq)),
            Some((TaskStatus::Queued, Some(9))),
            "另一页期间的排队状态必须保留"
        );
        assert_eq!(
            q.find_task("b.wav").map(|t| (t.status, t.queue_seq)),
            Some((TaskStatus::Pending, None)),
            "被删行恢复为待处理，不复活排队状态"
        );
        assert_eq!(q.selected_id(), Some("e.wav"), "期间的新选中不该被覆盖");
        assert_eq!(
            q.match_selected_id(),
            Some("f.wav"),
            "期间改过的选中不该被撤销写回旧值"
        );
    }

    #[test]
    fn multi_select_toggle_range_extend_select_all_and_collapse() {
        let mut q = QueueState {
            tasks: vec![
                task("a.wav"),
                task("b.wav"),
                task("c.wav"),
                task("d.wav"),
                scripted("s1.wav"),
                scripted("s2.wav"),
            ],
            ..QueueState::default()
        };

        q.select("b.wav");
        q.select_match("s1.wav");
        assert_eq!(q.selected_ids(TaskPageKind::Auto), vec!["b.wav"]);
        assert_eq!(q.selected_count(TaskPageKind::Auto), 1);
        assert_eq!(q.selected_ids(TaskPageKind::Script), vec!["s1.wav"]);
        assert_eq!(q.selected_count(TaskPageKind::Script), 1);

        // Ctrl+Click 切换增加与移除，移除主选中时自动落到剩余选中项。
        q.toggle_select(TaskPageKind::Auto, "d.wav");
        assert_eq!(q.selected_ids(TaskPageKind::Auto), vec!["b.wav", "d.wav"]);
        assert_eq!(q.selected_count(TaskPageKind::Auto), 2);
        assert_eq!(q.selected_id(), Some("d.wav"));
        q.toggle_select(TaskPageKind::Auto, "d.wav");
        assert_eq!(q.selected_ids(TaskPageKind::Auto), vec!["b.wav"]);
        assert_eq!(q.selected_count(TaskPageKind::Auto), 1);
        assert_eq!(q.selected_id(), Some("b.wav"));

        // Shift+Click 围绕固定锚点前后框选。
        q.range_select(TaskPageKind::Auto, "d.wav");
        assert_eq!(
            q.selected_ids(TaskPageKind::Auto),
            vec!["b.wav", "c.wav", "d.wav"]
        );
        assert_eq!(q.selected_count(TaskPageKind::Auto), 3);
        q.range_select(TaskPageKind::Auto, "a.wav");
        assert_eq!(q.selected_ids(TaskPageKind::Auto), vec!["a.wav", "b.wav"]);

        // Shift+↑/↓ 扩选到首尾夹紧不回绕。
        q.select("b.wav");
        assert_eq!(q.extend_selection(TaskPageKind::Auto, 1), Some(2));
        assert_eq!(q.selected_ids(TaskPageKind::Auto), vec!["b.wav", "c.wav"]);
        assert_eq!(q.extend_selection(TaskPageKind::Auto, 1), Some(3));
        assert_eq!(
            q.selected_ids(TaskPageKind::Auto),
            vec!["b.wav", "c.wav", "d.wav"]
        );
        assert_eq!(q.extend_selection(TaskPageKind::Auto, 1), Some(3));
        assert_eq!(q.selected_count(TaskPageKind::Auto), 3);

        // 全选只影响本页，不影响另一页。
        assert!(q.select_all(TaskPageKind::Auto));
        assert!(q.all_selected(TaskPageKind::Auto));
        assert_eq!(q.selected_count(TaskPageKind::Auto), 4);
        assert_eq!(q.selected_ids(TaskPageKind::Script), vec!["s1.wav"]);

        // Esc 折叠回主选中。
        assert!(q.collapse_multi_selection(TaskPageKind::Auto));
        assert_eq!(q.selected_count(TaskPageKind::Auto), 1);
        assert_eq!(q.selected_id(), Some("d.wav"));
        assert!(!q.collapse_multi_selection(TaskPageKind::Auto));
    }

    #[test]
    fn batch_remove_skips_running_and_undo_restores_rows_and_multi_selection() {
        let t0 = Instant::now();
        let mut running = task("b.wav");
        running.status = TaskStatus::Processing;
        let mut q = QueueState {
            tasks: vec![task("a.wav"), running, task("c.wav"), task("d.wav")],
            ..QueueState::default()
        };
        q.select("a.wav");
        q.toggle_select(TaskPageKind::Auto, "b.wav");
        q.toggle_select(TaskPageKind::Auto, "c.wav");

        let selected = q.selected_ids(TaskPageKind::Auto);
        let fx = q.remove_tasks(&selected, t0);
        assert!(fx.save_queue);
        assert_eq!(
            q.tasks().iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            vec!["b.wav", "d.wav"],
            "批量删除必须跳过运行中的任务"
        );
        assert_eq!(q.undo_live(t0).map(|u| u.removed), Some(2));
        assert_eq!(q.selected_ids(TaskPageKind::Auto), vec!["b.wav"]);

        let _ = q.undo_last(t0 + Duration::from_secs(1), Some("b.wav"));
        assert_eq!(
            q.tasks().iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            vec!["a.wav", "b.wav", "c.wav", "d.wav"]
        );
        assert_eq!(
            q.find_task("b.wav").map(|t| t.status),
            Some(TaskStatus::Processing),
            "撤销不能打断运行中任务"
        );
        assert_eq!(
            q.selected_ids(TaskPageKind::Auto),
            vec!["a.wav", "b.wav", "c.wav"],
            "撤销后应恢复删除前的多选集合"
        );
    }

    #[test]
    fn batch_language_and_hotword_respect_locks_and_compatibility() {
        let mut locked = task("a.wav");
        locked.status = TaskStatus::Processing;
        locked.language = "zh".into();
        let mut t2 = task("b.wav");
        t2.language = "zh".into();
        let mut t3 = task("c.wav");
        t3.language = "en".into();
        let mut q = QueueState {
            tasks: vec![locked, t2, t3],
            ..QueueState::default()
        };
        let zh_group = "zh-only".to_owned();
        let store = HotwordStore {
            groups: vec![HotwordGroup {
                id: zh_group.clone(),
                name: "中文组".into(),
                words: "一词".into(),
                language: "zh".into(),
            }],
            ..Default::default()
        };
        let ids = vec!["a.wav".into(), "b.wav".into(), "c.wav".into()];

        let _ = q.set_hotword_group_for_many(
            &ids,
            Some(zh_group.clone()),
            oneasr_core::ModelId::Qwen3Asr06B,
            &store,
        );
        assert_eq!(q.find_task("a.wav").unwrap().hotword_group, None);
        assert_eq!(
            q.find_task("b.wav").unwrap().hotword_group.as_deref(),
            Some(zh_group.as_str())
        );
        assert_eq!(
            q.find_task("c.wav").unwrap().hotword_group,
            None,
            "中文限定热词组不能绑到英文行"
        );

        let _ = q.set_language_for_many(&ids, "en", oneasr_core::ModelId::Qwen3Asr06B, &store);
        assert_eq!(q.find_task("a.wav").unwrap().language, "zh");
        assert_eq!(q.find_task("b.wav").unwrap().language, "en");
        assert_eq!(
            q.find_task("b.wav").unwrap().hotword_group,
            None,
            "切到英文后不兼容的中文热词组必须自动清掉"
        );
    }

    #[test]
    fn context_menu_selection_keeps_multi_selection_only_for_selected_rows() {
        let mut q = QueueState {
            tasks: vec![task("a.wav"), task("b.wav"), task("c.wav")],
            ..QueueState::default()
        };
        q.select("a.wav");
        q.toggle_select(TaskPageKind::Auto, "b.wav");

        q.prepare_context_menu_selection(TaskPageKind::Auto, "b.wav");
        assert_eq!(q.selected_ids(TaskPageKind::Auto), vec!["a.wav", "b.wav"]);

        q.prepare_context_menu_selection(TaskPageKind::Auto, "c.wav");
        assert_eq!(q.selected_ids(TaskPageKind::Auto), vec!["c.wav"]);
    }

    #[test]
    fn row_swipe_selects_range_reverses_on_backtrack_and_checkbox_unchecks() {
        let mut q = QueueState {
            tasks: vec![
                task("a.wav"),
                task("b.wav"),
                task("c.wav"),
                task("d.wav"),
                task("e.wav"),
            ],
            ..QueueState::default()
        };

        // 仅按下未拖入第二行：不激活滑选，click 正常走单击。
        q.begin_row_swipe(TaskPageKind::Auto, "a.wav", false, false);
        assert!(!q.consume_row_swipe_click());

        // 从行正文按住滑过 a -> d，再往回退到 b：范围实时伸缩。
        q.begin_row_swipe(TaskPageKind::Auto, "a.wav", false, false);
        assert!(q.update_row_swipe(TaskPageKind::Auto, "d.wav"));
        assert_eq!(
            q.selected_ids(TaskPageKind::Auto),
            vec!["a.wav", "b.wav", "c.wav", "d.wav"]
        );
        assert!(q.update_row_swipe(TaskPageKind::Auto, "b.wav"));
        assert_eq!(q.selected_ids(TaskPageKind::Auto), vec!["a.wav", "b.wav"]);
        assert!(q.consume_row_swipe_click());

        // 从未选复选框 d 滑到 e：保留原有 {a, b} 并叠加 {d, e}。
        q.begin_row_swipe(TaskPageKind::Auto, "d.wav", true, false);
        assert!(q.update_row_swipe(TaskPageKind::Auto, "e.wav"));
        assert_eq!(
            q.selected_ids(TaskPageKind::Auto),
            vec!["a.wav", "b.wav", "d.wav", "e.wav"]
        );
        assert!(q.consume_row_swipe_click());

        // 从已选复选框 a 滑到 b：批量取消勾选 a、b，保留 d、e。
        q.begin_row_swipe(TaskPageKind::Auto, "a.wav", true, false);
        assert!(q.update_row_swipe(TaskPageKind::Auto, "b.wav"));
        assert_eq!(q.selected_ids(TaskPageKind::Auto), vec!["d.wav", "e.wav"]);
        assert!(q.consume_row_swipe_click());
    }

    #[test]
    fn readonly_dirty_scripts_are_skipped_by_save_dirty_scripts() {
        let dir = crate::app::task::TaskTestDir::new();
        let mut q = QueueState::default();
        for (name, ext, raw) in [
            (
                "a.wav",
                "vtt",
                "WEBVTT\n\n00:00:01.000 --> 00:00:02.000\nold\n",
            ),
            (
                "b.wav",
                "ass",
                "[Events]\nDialogue: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,old",
            ),
        ] {
            let script_path = dir
                .0
                .join(format!("{}.{ext}", name.trim_end_matches(".wav")));
            std::fs::write(&script_path, raw).unwrap();
            let mut row = task(name);
            row.page = TaskPageKind::Script;
            let parsed = oneasr_core::transcript::read_transcript(&script_path).unwrap();
            let mut staged = crate::app::task::StagedTranscript::from_core_with_language(
                &parsed,
                Some(script_path.clone()),
                "zh",
            );
            staged.set_text("edited in memory".into());
            assert!(staged.dirty() && !staged.can_save_in_place());
            row.transcript = Some(staged);
            q.tasks.push(row);
        }
        let (saved, errors) = q.save_dirty_scripts();
        assert_eq!(saved, 0);
        assert!(errors.is_empty(), "只读文稿不能挡住保存并退出：{errors:?}");
        for (name, ext) in [("a.wav", "vtt"), ("b.wav", "ass")] {
            let path = dir
                .0
                .join(format!("{}.{ext}", name.trim_end_matches(".wav")));
            let on_disk = std::fs::read_to_string(path).unwrap();
            assert!(on_disk.contains("old"), "源文件不应被改写：{on_disk}");
            let row = q.find_task(name).unwrap();
            assert_eq!(row.script().unwrap().text(), "edited in memory");
            assert!(row.script().unwrap().dirty());
        }
    }

    #[test]
    fn empty_unsupported_and_duplicate_drops_emit_a_notice() {
        let dir = crate::app::task::TaskTestDir::new();
        let media = dir.0.join("clip.wav");
        let pdf = dir.0.join("notes.pdf");
        let empty = dir.0.join("empty-folder");
        std::fs::write(&media, b"stub").unwrap();
        std::fs::write(&pdf, b"pdf").unwrap();
        std::fs::create_dir_all(&empty).unwrap();
        let settings = Settings::default();
        let store = HotwordStore::default();
        let mut q = QueueState::default();
        let first = q.add_paths(vec![media.clone()], &settings, &store, Screen::Queue);
        assert!(first.notice.is_some());
        assert_eq!(q.tasks.len(), 1);
        for dropped in [vec![pdf], vec![media], vec![empty]] {
            let fx = q.add_paths(dropped, &settings, &store, Screen::Queue);
            let notice = fx.notice.expect("没有新增内容时不能静默无反应");
            assert_eq!(notice.kind, NoticeKind::Warn);
            assert_eq!(
                notice.text,
                crate::i18n::t(crate::i18n::L::DROP_NOTHING_ADDED)
            );
        }
        assert_eq!(q.tasks.len(), 1);
    }

    #[test]
    fn single_language_and_hotword_setters_respect_row_lock() {
        let store = HotwordStore {
            groups: vec![HotwordGroup {
                id: "zh-only".into(),
                name: "中文".into(),
                words: "一".into(),
                language: "zh".into(),
            }],
            ..Default::default()
        };
        let mut locked = task("locked.wav");
        locked.status = TaskStatus::Processing;
        locked.language = "zh".into();
        let mut free = task("free.wav");
        free.language = "zh".into();
        let mut q = QueueState {
            tasks: vec![locked, free],
            ..Default::default()
        };
        let asr = oneasr_core::ModelId::Qwen3Asr06B;
        q.set_language("locked.wav", "en", asr, &store);
        q.set_hotword_group("locked.wav", Some("zh-only".into()), asr);
        let locked = q.find_task("locked.wav").unwrap();
        assert_eq!(locked.language, "zh");
        assert_eq!(locked.hotword_group, None);

        q.set_language("free.wav", "en", asr, &store);
        q.set_hotword_group("free.wav", Some("zh-only".into()), asr);
        let free = q.find_task("free.wav").unwrap();
        assert_eq!(free.language, "en");
    }

    #[test]
    fn blank_transcript_drop_only_fills_an_unpaired_selection() {
        let dir = crate::app::task::TaskTestDir::new();
        let script = |name: &str, text: &str| {
            let path = dir.0.join(name);
            std::fs::write(&path, text).unwrap();
            path
        };
        let media = dir.0.join("clip.wav");
        std::fs::write(&media, b"stub").unwrap();
        let settings = Settings::default();
        let store = HotwordStore::default();
        let mut q = QueueState::default();
        q.add_paths(
            vec![media.clone(), script("clip.txt", "original")],
            &settings,
            &store,
            Screen::Transcript,
        );
        let id = q.tasks[0].id.clone();
        q.set_match_selected(Some(id.clone()));
        let replacement = script("other.txt", "replacement");
        let fx = q.add_paths(vec![replacement], &settings, &store, Screen::Transcript);
        assert_eq!(
            q.find_task(&id).unwrap().script().unwrap().text(),
            "original",
            "空白区拖入不能静默覆盖已挂文稿的选中行"
        );
        assert_eq!(fx.notice.map(|n| n.kind), Some(NoticeKind::Error));
    }
}

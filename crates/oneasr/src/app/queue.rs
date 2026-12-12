use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Instant;

use gpui_kit::*;
use oneasr_core::HotwordStore;
use oneasr_core::ModelId;
use oneasr_core::settings::Settings;

use crate::app::effects::{AppCommand, AppEffects};
use crate::app::hotwords::reconcile_hotword_group;
use crate::app::task::{Task, TaskStatus, accept_input_path};
use crate::app::{Notice, OneAsrApp};
use crate::i18n::L;
use crate::ui::Screen;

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

pub(crate) struct UndoState {
    pub(super) tasks: Vec<Task>,
    pub(super) selected: Option<String>,
    pub(crate) removed: usize,
    pub(crate) kind: UndoKind,
    pub(super) at: Instant,
}

impl UndoState {
    pub(crate) fn live(&self, now: Instant) -> bool {
        now.duration_since(self.at) < UNDO_WINDOW
    }

    pub(super) fn restore(self, tasks: &mut Vec<Task>, selected: &mut Option<String>) {
        *tasks = self.tasks;
        *selected = self.selected;
    }
}

pub(super) fn snapshot_before_destructive(
    tasks: Vec<Task>,
    selected: Option<String>,
    remove: Option<&str>,
    now: Instant,
    kind: UndoKind,
) -> (Vec<Task>, Option<String>, UndoState) {
    let kept: Vec<Task> = match remove {
        Some(id) => tasks.iter().filter(|t| t.id != id).cloned().collect(),
        None => Vec::new(),
    };
    let snapshot: Vec<Task> = tasks
        .iter()
        .cloned()
        .map(|mut task| {
            if matches!(task.status, TaskStatus::Processing | TaskStatus::Queued) {
                task.set_status(TaskStatus::Pending);
                task.queue_seq = None;
            }
            task
        })
        .collect();
    let next_selected = if remove.is_none() {
        None
    } else if selected.as_deref() == remove {
        kept.first().map(|t| t.id.clone())
    } else {
        selected.clone()
    };
    let removed = tasks.len() - kept.len();
    (
        kept,
        next_selected,
        UndoState {
            tasks: snapshot,
            selected,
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
    added > 0 && screen != Screen::Queue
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
        if matches!(task.status, TaskStatus::Pending | TaskStatus::Queued) {
            task.queue_seq = Some(next);
            if mark_queued {
                task.set_status(TaskStatus::Queued);
            }
            next += 1;
        }
    }
}

/// (任务数, 行高表)。
type ItemSizesCache = Option<(usize, Rc<Vec<Size<Pixels>>>)>;

#[derive(Default)]
pub(crate) struct QueueState {
    pub(super) tasks: Vec<Task>,
    pub(super) selected: Option<String>,
    pub(super) undo: Option<UndoState>,
    clear_confirm: Option<Instant>,
    /// 虚拟列表行高缓存，以任务数为键：渲染每帧调用、行高恒定，没必要每帧
    /// 重建上千项的 Vec 再让列表内部逐项比较。
    item_sizes_cache: RefCell<ItemSizesCache>,
}

impl QueueState {
    pub(crate) fn tasks(&self) -> &[Task] {
        &self.tasks
    }

    /// 虚拟列表行高表：以任务数为键缓存（行高是编译期常量 ROW_2）。
    pub(crate) fn item_sizes(&self) -> Rc<Vec<Size<Pixels>>> {
        let len = self.tasks.len();
        let mut cache = self.item_sizes_cache.borrow_mut();
        let hit = cache
            .as_ref()
            .filter(|(n, _)| *n == len)
            .map(|(_, sizes)| sizes.clone());
        match hit {
            Some(sizes) => sizes,
            None => {
                let sizes: Rc<Vec<Size<Pixels>>> = Rc::new(
                    (0..len)
                        .map(|_| size(px(0.0), px(crate::design::tokens::size::ROW_2)))
                        .collect(),
                );
                *cache = Some((len, sizes.clone()));
                sizes
            }
        }
    }

    pub(crate) fn selected_id(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    pub(crate) fn set_selected(&mut self, id: Option<String>) {
        self.selected = id;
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

    pub(crate) fn undo_live(&self, now: Instant) -> Option<&UndoState> {
        self.undo.as_ref().filter(|u| u.live(now))
    }

    pub(crate) fn expire_undo(&mut self, now: Instant) -> bool {
        self.undo.take_if(|u| !u.live(now)).is_some()
    }

    pub(crate) fn clear_armed(&self, now: Instant) -> bool {
        self.clear_confirm
            .is_some_and(|at| now.saturating_duration_since(at) < CLEAR_CONFIRM_WINDOW)
    }

    pub(crate) fn expire_clear_confirm(&mut self, now: Instant) -> bool {
        self.clear_confirm
            .take_if(|at| now.saturating_duration_since(*at) >= CLEAR_CONFIRM_WINDOW)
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
        for t in &mut self.tasks {
            if t.status == TaskStatus::Queued {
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

    pub(crate) fn save_dirty_scripts(&mut self) -> (usize, Vec<String>) {
        let dirty_ids: Vec<(String, String)> = self
            .tasks
            .iter()
            .filter(|t| t.script().is_some_and(|s| s.dirty()))
            .map(|t| (t.id.clone(), t.name.clone()))
            .collect();
        let mut saved = 0usize;
        let mut errors = Vec::new();
        for (id, name) in dirty_ids {
            let outcome = self
                .find_task_mut(&id)
                .and_then(|t| t.script_mut())
                .map(|st| st.save());
            match outcome {
                Some(Ok(())) => saved += 1,
                Some(Err(err)) => errors.push(format!("{name}：{err}")),
                None => {}
            }
        }
        (saved, errors)
    }

    pub(crate) fn records(&self) -> Vec<oneasr_core::task::QueueRecord> {
        self.tasks
            .iter()
            .filter(|task| task.status != TaskStatus::Done)
            .map(|task| oneasr_core::task::QueueRecord {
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
            task.id = record.id;
            crate::app::task::bump_task_id_counter(&task.id);
            task.hotword_group = record.hotword_group;
            if let Some(secs) = record.duration_secs {
                task.duration = crate::app::task::DurationState::Known(secs);
            } else {
                probe_commands.push(AppCommand::ProbeDuration {
                    id: task.id.clone(),
                    path,
                });
            }
            if let Some(raw) = record.transcript.as_ref().map(PathBuf::from)
                && let Ok(transcript) = oneasr_core::transcript::read_transcript(&raw)
            {
                task.transcript = Some(crate::app::task::StagedTranscript::from_core(
                    &transcript,
                    Some(raw),
                ));
            }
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
        let (media, scripts) = split_dropped(&paths);

        let first_new = self.tasks.len();
        let mut added = 0usize;
        let mut effects = AppEffects::notify().with_save_queue();
        for path in media.iter().cloned() {
            if !accept_input_path(&path) {
                continue;
            }
            if self.tasks.iter().any(|t| t.path == path) {
                continue;
            }
            let asr = settings.selected_asr_id();
            let mut task = Task::from_path(path, settings.language.clone());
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

        let mut paired = 0usize;
        for script in scripts {
            let rows: Vec<(PathBuf, bool)> = self.tasks[first_new..]
                .iter()
                .map(|t| (t.path.clone(), t.transcript.is_some()))
                .collect();
            let target = script_target(&rows, &script).map(|ix| first_new + ix);
            match target {
                Some(ix) => {
                    if let Ok(t) = oneasr_core::transcript::read_transcript(&script) {
                        self.tasks[ix].transcript = Some(
                            crate::app::task::StagedTranscript::from_core(&t, Some(script.clone())),
                        );
                        paired += 1;
                    }
                }
                None => match self.selected.clone() {
                    Some(id) => {
                        let attach_fx = self.attach_transcript(&id, script.clone());
                        effects.merge(attach_fx);
                    }
                    None => {
                        effects.notice = Some(Notice::error(crate::i18n::t(L::SCRIPT_NO_MEDIA)));
                    }
                },
            }
        }
        if added > 0 {
            effects.notice = Some(Notice::info(if paired > 0 {
                crate::i18n::script_paired(paired)
            } else {
                crate::i18n::tasks_added(added)
            }));
            effects.jump_to_queue = jumps_to_queue(screen, added);
            effects.scroll_queue_to =
                Some((self.tasks.len().saturating_sub(1), ScrollStrategy::Bottom));
        }
        effects
    }

    pub(crate) fn remove_task(&mut self, id: &str, now: Instant) -> AppEffects {
        let running = self
            .tasks
            .iter()
            .any(|t| t.id == id && t.status == TaskStatus::Processing);
        let (kept, selected, snapshot) = snapshot_before_destructive(
            std::mem::take(&mut self.tasks),
            self.selected.take(),
            Some(id),
            now,
            UndoKind::Remove,
        );
        self.tasks = kept;
        self.selected = selected;
        self.undo = Some(snapshot);
        let mut effects = AppEffects::notify().with_save_queue();
        if running {
            effects.commands.push(AppCommand::StopTask(id.to_owned()));
        }
        effects
    }

    pub(crate) fn clear_all(&mut self, now: Instant) -> AppEffects {
        let needs = clear_needs_confirm(&self.tasks);
        let armed = self.clear_armed(now);
        if needs && !armed {
            self.clear_confirm = Some(now);
            return AppEffects::notice(Notice::warn(crate::i18n::t(L::CLEAR_RUNNING_CONFIRM)));
        }
        self.clear_confirm = None;
        let (kept, selected, snapshot) = snapshot_before_destructive(
            std::mem::take(&mut self.tasks),
            self.selected.take(),
            None,
            now,
            UndoKind::Clear,
        );
        self.tasks = kept;
        self.selected = selected;
        self.undo = Some(snapshot);
        let mut effects = AppEffects::notify().with_save_queue();
        if needs {
            effects.commands.push(AppCommand::HaltRun);
        }
        effects
    }

    pub(crate) fn undo_last(&mut self, now: Instant, running_id: Option<&str>) -> AppEffects {
        match self.undo.take_if(|u| u.live(now)) {
            Some(mut state) => {
                let live_running = running_id.and_then(|rid| self.find_task(rid).cloned());
                for task in &mut state.tasks {
                    if matches!(task.status, TaskStatus::Processing | TaskStatus::Queued) {
                        task.set_status(TaskStatus::Pending);
                        task.queue_seq = None;
                    }
                }
                state.restore(&mut self.tasks, &mut self.selected);
                if let Some(active) = live_running {
                    if let Some(slot) = self.find_task_mut(&active.id) {
                        *slot = active;
                    } else {
                        self.tasks.push(active);
                    }
                }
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
    }

    pub(crate) fn clear_selection(&mut self) -> bool {
        if self.selected.is_some() {
            self.selected = None;
            true
        } else {
            false
        }
    }

    pub(crate) fn move_selection(&mut self, delta: isize) -> Option<usize> {
        if self.tasks.is_empty() {
            return None;
        }
        let current = self
            .selected
            .as_deref()
            .and_then(|id| self.tasks.iter().position(|t| t.id == id));
        let ix = next_selection(current, self.tasks.len(), delta)?;
        self.selected = Some(self.tasks[ix].id.clone());
        Some(ix)
    }

    pub(crate) fn step_selection(&mut self, delta: isize) -> bool {
        if self.tasks.is_empty() {
            return false;
        }
        let current = self
            .selected
            .as_deref()
            .and_then(|id| self.tasks.iter().position(|t| t.id == id))
            .unwrap_or(0) as isize;
        let next = (current + delta).rem_euclid(self.tasks.len() as isize) as usize;
        self.selected = Some(self.tasks[next].id.clone());
        true
    }

    pub(crate) fn summary(&self) -> String {
        if self.tasks.is_empty() {
            return crate::i18n::t(L::QUEUE_EMPTY).into();
        }
        let pending = self
            .tasks
            .iter()
            .filter(|t| t.status == TaskStatus::Pending)
            .count();
        let running = self
            .tasks
            .iter()
            .filter(|t| t.status == TaskStatus::Processing)
            .count();
        let done = self
            .tasks
            .iter()
            .filter(|t| t.status == TaskStatus::Done)
            .count();
        crate::i18n::queue_summary(self.tasks.len(), pending, running, done)
    }

    pub(crate) fn set_language(
        &mut self,
        id: &str,
        lang: &str,
        asr: ModelId,
        hotwords: &HotwordStore,
    ) -> AppEffects {
        if let Some(t) = self.find_task_mut(id) {
            t.language = lang.to_owned();
            t.hotword_group =
                reconcile_hotword_group(hotwords, asr, &t.language, t.hotword_group.clone());
        }
        AppEffects::notify().with_save_queue()
    }

    pub(crate) fn set_hotword_group(
        &mut self,
        id: &str,
        group: Option<String>,
        asr: ModelId,
    ) -> AppEffects {
        if let Some(t) = self.find_task_mut(id)
            && asr.supports_hotwords(&t.language)
        {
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
        let Some(language) = self.find_task(id).map(|t| t.language.clone()) else {
            return AppEffects::default();
        };
        let mut changed = 0usize;
        for row in &mut self.tasks {
            if row.id == id || row.status.locks_row_actions() {
                continue;
            }
            row.language = language.clone();
            row.hotword_group =
                reconcile_hotword_group(hotwords, asr, &row.language, row.hotword_group.take());
            changed += 1;
        }
        AppEffects::notice(Notice::info(crate::i18n::applied_to_all(changed))).with_save_queue()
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
        self.undo = None;
        self.clear_confirm = None;
    }
}

impl OneAsrApp {
    pub(crate) fn tasks(&self) -> &[Task] {
        self.queue.tasks()
    }

    pub(crate) fn queue_item_sizes(&self) -> Rc<Vec<Size<Pixels>>> {
        self.queue.item_sizes()
    }

    pub(crate) fn selected_id(&self) -> Option<&str> {
        self.queue.selected_id()
    }

    pub(crate) fn pick_files(&mut self, cx: &mut Context<Self>) {
        if self.picking {
            return;
        }
        self.picking = true;
        self.apply_effects(AppEffects::command(AppCommand::PickFiles), cx);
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
        if self.is_editing_task(id) {
            self.cancel_transcript_line(cx);
        }
        let effects = self.queue.remove_task(id, Instant::now());
        self.apply_effects(effects, cx);
    }

    pub(crate) fn clear_armed(&self) -> bool {
        self.queue.clear_armed(Instant::now())
    }

    pub(crate) fn clear_all(&mut self, cx: &mut Context<Self>) {
        let effects = self.queue.clear_all(Instant::now());
        if effects.save_queue {
            self.cancel_transcript_line(cx);
            self.runner.clear_batch();
        }
        self.apply_effects(effects, cx);
    }

    pub(crate) fn undo_live(&self) -> Option<&UndoState> {
        self.queue.undo_live(Instant::now())
    }

    pub(crate) fn undo_last(&mut self, cx: &mut Context<Self>) {
        self.cancel_transcript_line(cx);
        let running = self.runner.running_id().map(str::to_owned);
        let effects = self.queue.undo_last(Instant::now(), running.as_deref());
        self.apply_effects(effects, cx);
    }

    pub(crate) fn select(&mut self, id: &str, cx: &mut Context<Self>) {
        self.queue.select(id);
        cx.notify();
    }

    pub(crate) fn clear_selection(&mut self, cx: &mut Context<Self>) {
        if self.queue.clear_selection() {
            cx.notify();
        }
    }

    pub(crate) fn selected_task(&self) -> Option<&Task> {
        self.queue.selected_task()
    }

    pub(crate) fn open_transcript_for(&mut self, id: &str, cx: &mut Context<Self>) {
        let attached = self
            .queue
            .find_task(id)
            .map(|t| t.script().is_some())
            .unwrap_or(false);
        self.queue.select(id);
        if attached {
            self.screen = Screen::Transcript;
            cx.notify();
        } else {
            self.pick_transcript(id, cx);
        }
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
        if self.screen != Screen::Queue {
            return;
        }
        if let Some(ix) = self.queue.move_selection(delta) {
            self.queue_scroll.scroll_to_item(ix, ScrollStrategy::Center);
            cx.notify();
        }
    }

    pub(crate) fn select_prev_row(&mut self, cx: &mut Context<Self>) {
        self.move_queue_selection(-1, cx);
    }

    pub(crate) fn select_next_row(&mut self, cx: &mut Context<Self>) {
        self.move_queue_selection(1, cx);
    }

    pub(crate) fn start_selected_row(&mut self, cx: &mut Context<Self>) {
        let Some(task) = self.selected_task().cloned() else {
            return;
        };
        if task.status.locks_row_actions() || task.status == TaskStatus::Queued {
            self.stop_task(&task.id, cx);
        } else {
            self.start_task(&task.id, cx);
        }
    }

    pub(crate) fn delete_selected_row(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.queue.selected_id().map(str::to_owned) else {
            return;
        };
        self.remove_task(&id, cx);
    }

    pub(crate) fn select_next_task(&mut self, cx: &mut Context<Self>) {
        if self.queue.step_selection(1) {
            cx.notify();
        }
    }

    pub(crate) fn select_prev_task(&mut self, cx: &mut Context<Self>) {
        if self.queue.step_selection(-1) {
            cx.notify();
        }
    }

    pub fn queue_summary(&self) -> String {
        self.queue.summary()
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
    use super::{
        QueueState, UNDO_WINDOW, UndoKind, assign_queue_positions, clear_needs_confirm,
        expand_dropped_dirs, jumps_to_queue, next_selection, script_target,
        snapshot_before_destructive, split_dropped, stem_key,
    };
    use crate::app::NoticeKind;
    use crate::app::effects::AppCommand;
    use crate::app::task::{Task, TaskModels, TaskStatus};
    use crate::ui::Screen;
    use oneasr_core::{HotwordGroup, HotwordStore, ModelId, settings::Settings};
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    fn task(name: &str) -> Task {
        let mut task = Task::from_path(PathBuf::from(name), "zh");
        task.id = name.to_owned();
        task
    }

    #[test]
    fn queue_item_sizes_cache_reuses_until_len_changes() {
        let mut q = QueueState {
            tasks: vec![task("a.wav"), task("b.wav")],
            ..Default::default()
        };
        let first = q.item_sizes();
        assert_eq!(first.len(), 2);
        assert!(first.iter().all(|s| f32::from(s.height) == 56.0));
        let again = q.item_sizes();
        assert!(
            std::rc::Rc::ptr_eq(&first, &again),
            "len 未变时必须复用同一 Rc"
        );
        q.tasks.push(task("c.wav"));
        let grown = q.item_sizes();
        assert_eq!(grown.len(), 3, "len 变化后必须按新长度重建");
        assert!(!std::rc::Rc::ptr_eq(&first, &grown));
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
    fn adding_files_jumps_back_to_the_queue_from_any_other_screen() {
        for screen in [
            Screen::Transcript,
            Screen::Hotwords,
            Screen::Stats,
            Screen::History,
            Screen::Settings,
            Screen::Guide,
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
    fn queue_state_clear_all_arms_first_then_halts_on_second_click() {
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
        assert!(q.clear_armed(t0 + Duration::from_secs(1)));
        assert_eq!(
            first.notice.as_ref().map(|n| n.kind),
            Some(NoticeKind::Warn)
        );

        let second = q.clear_all(t0 + Duration::from_secs(1));
        assert!(q.tasks().is_empty());
        assert!(matches!(second.commands.as_slice(), [AppCommand::HaltRun]));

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
            Screen::Settings,
        );
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(q.tasks().len(), 1);
        assert_eq!(
            q.tasks()[0].script().map(|s| s.line_count()),
            Some(2),
            "同名文稿应自动挂接"
        );
        assert!(fx.jump_to_queue, "从非队列屏添加应跳回队列");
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
    fn remove_transcript_undo_never_resurrects_zombie_processing() {
        let t0 = Instant::now();
        let mut q = QueueState::default();
        let mut a = task("a.wav");
        a.status = TaskStatus::Processing;
        let mut b = task("b.wav");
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
        assert_eq!(
            q.find_task("a.wav").map(|t| t.status),
            Some(TaskStatus::Pending),
            "空闲时撤销移除文稿不得复活出僵尸 Processing"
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
}

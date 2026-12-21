use std::path::PathBuf;
use std::time::Instant;
use std::{cell::RefCell, collections::HashSet, ops::Range, rc::Rc};

use gpui_kit::*;

use crate::app::confirm::{Confirm, ConfirmKind};
use crate::app::effects::{AppCommand, AppEffects};
use crate::app::queue::{QueueState, UndoKind};
use crate::app::{Notice, OneAsrApp, UndoState};
use crate::i18n::{L, t};

use super::task::StagedTranscript;
use gpui_kit::component::input::{
    EditorState, InputEvent, InputState, LineDecoration, LineDecorationProvider, Position,
    RangeDecoration, RangeDecorationCollection, RangeDecorationStyle,
};
use oneasr_core::sentence_boundary::{
    SubtitleLengthPreset, SubtitleLineBudget, count_line_units, subtitle_line_budget,
    subtitle_line_budget_for_limit,
};

// 文稿按计量方式分别记住选择，切换任务时按正文语言重新解析预设。
pub const PRESETS: [SubtitleLengthPreset; 3] = [
    SubtitleLengthPreset::Short,
    SubtitleLengthPreset::Standard,
    SubtitleLengthPreset::Loose,
];
pub const MIN_LIMIT: u32 = 4;
pub const MAX_CHAR_LIMIT: u32 = 80;
pub const MAX_WORD_LIMIT: u32 = 60;
pub fn clamp_limit(n: u32, chars: bool) -> u32 {
    n.clamp(
        MIN_LIMIT,
        if chars {
            MAX_CHAR_LIMIT
        } else {
            MAX_WORD_LIMIT
        },
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TranscriptLengthRule {
    Preset(SubtitleLengthPreset),
    Custom(u32),
}
impl Default for TranscriptLengthRule {
    fn default() -> Self {
        Self::Preset(SubtitleLengthPreset::Standard)
    }
}
impl TranscriptLengthRule {
    pub fn budget(self, lang: &str) -> SubtitleLineBudget {
        use SubtitleLengthPreset::*;
        match self {
            Self::Preset(p) => subtitle_line_budget(
                match p {
                    Short => "short",
                    Standard => "standard",
                    Loose => "loose",
                },
                lang,
            ),
            Self::Custom(n) => subtitle_line_budget_for_limit(n, lang),
        }
    }
    fn normalized(n: u32, lang: &str, chars: bool) -> Self {
        let n = clamp_limit(n, chars);
        PRESETS
            .into_iter()
            .map(Self::Preset)
            .find(|p| p.budget(lang).limit == n)
            .unwrap_or(Self::Custom(n))
    }
}

impl OneAsrApp {
    pub fn transcript_rule(&self, chars: bool) -> TranscriptLengthRule {
        if chars {
            self.transcript_char_rule
        } else {
            self.transcript_word_rule
        }
    }
    pub fn transcript_budget_for(&self, st: &StagedTranscript) -> SubtitleLineBudget {
        self.transcript_rule(st.is_char_based())
            .budget(st.measure_language())
    }
    fn set_length_rule(&mut self, rule: TranscriptLengthRule, chars: bool, cx: &mut Context<Self>) {
        if chars {
            self.transcript_char_rule = rule
        } else {
            self.transcript_word_rule = rule
        }
        cx.notify();
    }
    pub fn set_transcript_preset(
        &mut self,
        p: SubtitleLengthPreset,
        chars: bool,
        cx: &mut Context<Self>,
    ) {
        crate::app::note_activation();
        self.set_length_rule(TranscriptLengthRule::Preset(p), chars, cx);
    }
    pub fn set_transcript_custom_limit(
        &mut self,
        n: u32,
        lang: &str,
        chars: bool,
        cx: &mut Context<Self>,
    ) {
        self.set_length_rule(TranscriptLengthRule::normalized(n, lang, chars), chars, cx);
    }
}

pub(crate) fn over_budget_rows(text: &str, measure_lang: &str, target: usize) -> Vec<usize> {
    // 编辑器按换行符划分缓冲区行，空行也占行号。
    text.split('\n')
        .enumerate()
        .filter_map(|(row, line)| (count_line_units(line, measure_lang) > target).then_some(row))
        .collect()
}

pub(crate) fn next_over_budget_row(rows: &[usize], current_row: usize) -> Option<usize> {
    rows.iter()
        .copied()
        .find(|&row| row > current_row)
        .or_else(|| rows.first().copied())
}

struct OverBudgetLineProvider {
    rows: Rc<RefCell<HashSet<usize>>>,
}

impl LineDecorationProvider for OverBudgetLineProvider {
    fn line_decorations(&self, rows: Range<usize>, cx: &App) -> Vec<LineDecoration> {
        let color = crate::design::ink(cx).warn_soft;
        let over = self.rows.borrow();
        rows.filter(|row| over.contains(row))
            .map(|row| LineDecoration::new(row).with_background(color))
            .collect()
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct EditorGeometry {
    pub editor_wrap_width: f32,
    pub text_left: f32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum HistoryOp {
    Undo,
    Redo,
}

// 编辑器持有唯一的历史栈。两端的计数排除途中再次出现的相同文本。
#[derive(Default)]
pub(crate) struct TranscriptHistory {
    baseline_text: String,
    baseline_visits: usize,
    tip_text: String,
    tip_visits: usize,
    pub can_undo: bool,
    pub can_redo: bool,
    pub pending_history: Option<HistoryOp>,
}

impl TranscriptHistory {
    fn new(text: &str) -> Self {
        Self {
            baseline_text: text.into(),
            tip_text: text.into(),
            ..Self::default()
        }
    }

    fn change(&mut self, old: &str, text: &str) {
        match self.pending_history.take() {
            None => {
                self.can_undo = true;
                self.can_redo = false;
                self.baseline_visits += usize::from(text == self.baseline_text);
                text.clone_into(&mut self.tip_text);
                self.tip_visits = 0;
            }
            Some(HistoryOp::Undo) => {
                self.can_redo = true;
                self.baseline_visits = self
                    .baseline_visits
                    .saturating_sub(usize::from(old == self.baseline_text));
                self.can_undo = text != self.baseline_text || self.baseline_visits > 0;
                self.tip_visits += usize::from(text == self.tip_text);
            }
            Some(HistoryOp::Redo) => {
                self.can_undo = true;
                self.tip_visits = self
                    .tip_visits
                    .saturating_sub(usize::from(old == self.tip_text));
                self.can_redo = text != self.tip_text || self.tip_visits > 0;
                self.baseline_visits += usize::from(text == self.baseline_text);
            }
        }
    }
}

pub(crate) struct TranscriptEditorState {
    pub history: TranscriptHistory,
    pub task_id: String,
    pub state: Entity<EditorState>,
    over_budget_rows: Rc<RefCell<HashSet<usize>>>,
    synced_text: String,
    reset_history: bool,
    synced_budget: (u32, String),
    pub len_input: Entity<InputState>,
    _len_sub: Subscription,
    pub geometry: Rc<std::cell::Cell<EditorGeometry>>,
    pub search_decorations: RangeDecorationCollection,
    search_colors: Option<(Hsla, Hsla)>,
    pub search_open: bool,
    pub search_replace: bool,
    pub search_case_sensitive: bool,
    pub search_input: Entity<InputState>,
    pub replace_input: Entity<InputState>,
    search_lang: oneasr_core::i18n::UiLang,
    _search_sub: Subscription,
    _replace_sub: Subscription,
    pub guide_hover: bool,
    // 鼠标横坐标与标尺偏移量的差值、当前未取整的标尺偏移量。
    pub guide_drag: Option<(f32, f32)>,
    pub cursor_line: usize,
    _change_sub: Subscription,
    _observe_sub: Subscription,
}
impl TranscriptEditorState {
    pub fn over_count(&self) -> usize {
        self.over_budget_rows.borrow().len()
    }

    fn sync_search_decorations(&mut self, cx: &mut App) {
        let ink = crate::design::ink(cx);
        self.search_colors = Some((ink.accent, ink.warn));
        let matcher = &self.state.read(cx).search_session().matcher;
        let ranges = matcher.matched_ranges();
        let current = matcher.current_match_index();
        let mut marks = Vec::with_capacity(ranges.len() + 1);
        for (ix, range) in ranges.iter().enumerate() {
            let color = if ix == current {
                ink.accent.alpha(0.24)
            } else {
                ink.warn.alpha(0.22)
            };
            marks.push(
                RangeDecoration::new(range.clone())
                    .with_style(RangeDecorationStyle::Fill)
                    .with_color(color),
            );
            if ix == current {
                marks.push(
                    RangeDecoration::new(range.clone())
                        .with_style(RangeDecorationStyle::Frame)
                        .with_color(ink.accent),
                );
            }
        }
        self.search_decorations.set(marks, cx);
    }

    fn sync_decorations(&mut self) {
        let (limit, lang) = &self.synced_budget;
        let rows = over_budget_rows(&self.synced_text, lang, *limit as usize);
        *self.over_budget_rows.borrow_mut() = rows.into_iter().collect();
    }
}
pub(crate) fn broken_text(input: &str, lang: &str, limit: u32) -> String {
    oneasr_core::sentence_boundary::break_long_lines_with_limit(input, lang, limit)
}

pub(crate) enum RereadOutcome {
    Confirm(Confirm),
    Effects(AppEffects),
    Noop,
}

impl QueueState {
    pub(crate) fn attach_transcript(&mut self, id: &str, path: PathBuf) -> AppEffects {
        if self
            .find_task(id)
            .is_some_and(|t| t.status.locks_transcript_actions())
        {
            return AppEffects::notice(Notice::warn(crate::i18n::t(L::TR_EDIT_LOCKED)));
        }
        let task_language = self
            .find_task(id)
            .map(|t| t.language.clone())
            .unwrap_or_default();
        match oneasr_core::transcript::read_transcript(&path) {
            Ok(t) => {
                let staged = crate::app::task::StagedTranscript::from_core_with_language(
                    &t,
                    Some(path),
                    &task_language,
                );
                if let Some(task) = self.find_task_mut(id) {
                    task.page = crate::app::task::TaskPageKind::Script;
                    task.transcript = Some(staged);
                }
                // 挂载改变任务归属页：自动页选中若还指着这条，拨到本页下一条。
                self.reconcile_selections();
                AppEffects::notice(Notice::ok(crate::i18n::t(L::SCRIPT_ATTACHED_OK)))
                    .with_save_queue()
            }
            Err(err) => AppEffects::notice(Notice::error(err.to_string())),
        }
    }

    pub(crate) fn remove_transcript(&mut self, id: &str, now: Instant) -> AppEffects {
        if self
            .find_task(id)
            .is_some_and(|t| t.status.locks_transcript_actions())
        {
            return AppEffects::notice(Notice::warn(crate::i18n::t(L::TR_EDIT_LOCKED)));
        }
        // 撤销只还这一行的文稿：快照只存这行移除前的文稿，其余行与本行
        // 期间的进度都不进凭据，撤销也不会把整表回滚到移除那一刻。
        let staged = self.find_task(id).and_then(|t| t.transcript.clone());
        let selected_before = self.selected.clone();
        let match_before = self.match_selected.clone();
        let multi_before = self.multi_selected.clone();
        let match_multi_before = self.match_multi_selected.clone();
        if let Some(t) = self.find_task_mut(id) {
            t.transcript = None;
        }
        // 移除只解除挂载，任务和选中仍留在文稿匹配页。
        self.reconcile_selections();
        self.undo = Some(UndoState {
            tasks: Vec::new(),
            positions: Vec::new(),
            script_restore: Some((id.to_owned(), staged)),
            selected: selected_before,
            match_selected: match_before,
            after_selected: self.selected.clone(),
            after_match_selected: self.match_selected.clone(),
            multi_selected: multi_before,
            match_multi_selected: match_multi_before,
            after_multi_selected: self.multi_selected.clone(),
            after_match_multi_selected: self.match_multi_selected.clone(),
            removed: 0,
            kind: UndoKind::Script,
            at: now,
        });
        AppEffects::notify().with_save_queue()
    }

    pub(crate) fn prepare_smart_break(&self, id: &str, limit: u32) -> AppEffects {
        // 断句语言用文稿定下的计量语言（正文主导），不用任务语言：任务标中文、
        // 正文英文时按英文 16 词切，与预算和列头计数同口径。
        let Some((input, lang)) = self.find_task(id).and_then(|t| {
            t.script()
                .map(|s| (s.text().to_owned(), s.measure_language().to_owned()))
        }) else {
            return AppEffects::default();
        };
        AppEffects::notice(Notice::info(crate::i18n::t(L::SPLITTING))).with_command(
            AppCommand::SmartBreak {
                id: id.to_owned(),
                input,
                lang,
                limit,
            },
        )
    }

    pub(crate) fn apply_broken_transcript(
        &mut self,
        id: &str,
        input: &str,
        text: String,
    ) -> AppEffects {
        let mut effects = AppEffects::notify();
        if let Some(st) = self
            .tasks
            .iter_mut()
            .find(|t| {
                t.id == id
                    && !t.status.locks_transcript_actions()
                    && t.script().map(|s| s.text()) == Some(input)
            })
            .and_then(|t| t.script_mut())
        {
            let changed = text != input;
            st.set_text(text);
            effects.notice = Some(if changed {
                Notice::ok(crate::i18n::t(L::SPLIT_DONE))
            } else {
                Notice::info(crate::i18n::t(L::SPLIT_NO_CHANGE))
            });
        }
        effects
    }

    pub(crate) fn request_polish(&self, id: &str) -> Option<Confirm> {
        self.find_task(id)?.script()?;
        Some(Confirm {
            kind: ConfirmKind::Polish {
                task: id.to_owned(),
            },
            title: crate::i18n::t(L::POLISH_TITLE).to_owned(),
            body: crate::i18n::t(L::POLISH_BODY).to_owned(),
            primary: crate::i18n::t(L::POLISH_OK).to_owned(),
            secondary: None,
            cancel: crate::i18n::t(L::HISTORY_EXPORT_CANCEL).to_owned(),
            primary_danger: false,
            secondary_danger: false,
        })
    }

    pub(crate) fn polish_now(&mut self, id: &str) -> AppEffects {
        if self
            .find_task(id)
            .is_some_and(|t| t.status.locks_transcript_actions())
        {
            return AppEffects::notice(Notice::warn(crate::i18n::t(L::TR_EDIT_LOCKED)));
        }
        if let Some(st) = self.find_task_mut(id).and_then(|t| t.script_mut()) {
            let out = oneasr_core::subtitle::polish::polish_text(st.text());
            st.set_text(out);
        }
        AppEffects::notice(Notice::ok(crate::i18n::t(L::POLISHED)))
    }

    pub(crate) fn reread_transcript(&mut self, id: &str) -> RereadOutcome {
        let Some(script) = self.find_task(id).and_then(|t| t.script()) else {
            return RereadOutcome::Noop;
        };
        if !script.dirty() {
            return RereadOutcome::Effects(self.reread_transcript_now(id));
        }
        RereadOutcome::Confirm(Confirm {
            kind: ConfirmKind::RereadTranscript {
                task: id.to_owned(),
            },
            title: crate::i18n::t(L::TR_REREAD_TITLE).to_owned(),
            body: crate::i18n::t(L::TR_REREAD_DESC).to_owned(),
            primary: crate::i18n::t(L::TR_REREAD_OK).to_owned(),
            secondary: None,
            cancel: crate::i18n::t(L::HISTORY_EXPORT_CANCEL).to_owned(),
            primary_danger: true,
            secondary_danger: false,
        })
    }

    pub(crate) fn reread_transcript_now(&mut self, id: &str) -> AppEffects {
        if self
            .find_task(id)
            .is_some_and(|t| t.status.locks_transcript_actions())
        {
            return AppEffects::notice(Notice::warn(crate::i18n::t(L::TR_EDIT_LOCKED)));
        }
        let Some((path, task_language)) = self
            .find_task(id)
            .and_then(|t| t.script()?.path.clone().map(|p| (p, t.language.clone())))
        else {
            return AppEffects::default();
        };
        match oneasr_core::transcript::read_transcript(&path) {
            Ok(parsed) => {
                let staged = crate::app::task::StagedTranscript::from_core_with_language(
                    &parsed,
                    Some(path),
                    &task_language,
                );
                if let Some(task) = self.find_task_mut(id) {
                    task.page = crate::app::task::TaskPageKind::Script;
                    task.transcript = Some(staged);
                }
                AppEffects::notify()
            }
            Err(err) => AppEffects::notice(Notice::error(err.to_string())),
        }
    }

    pub(crate) fn save_transcript(&mut self, id: &str) -> AppEffects {
        let Some(task) = self
            .find_task_mut(id)
            .filter(|t| !t.status.locks_transcript_actions())
        else {
            return AppEffects::notice(Notice::warn(crate::i18n::t(L::TR_EDIT_LOCKED)));
        };
        match task.script_mut().map(|st| st.save()) {
            Some(Ok(())) => AppEffects::notice(Notice::ok(crate::i18n::t(L::TR_SAVED)))
                .with_beep(crate::sfx::Sfx::Click),
            Some(Err(err)) => AppEffects::notice(Notice::error(err)),
            None => AppEffects::notice(Notice::warn(crate::i18n::t(L::TR_SAVE_NO_PATH))),
        }
    }
}

impl OneAsrApp {
    pub(crate) fn clear_transcript_editor(&mut self) {
        self.transcript_editor = None;
        self.transcript_editor_preserve_undo = false;
    }

    pub(crate) fn ensure_transcript_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let preserve = std::mem::take(&mut self.transcript_editor_preserve_undo);
        let Some((id, script)) = self
            .queue
            .match_selected_task()
            .and_then(|task| Some((&task.id, task.script()?)))
        else {
            self.clear_transcript_editor();
            return;
        };
        let text = script.text();
        let budget = (
            self.transcript_budget_for(script).limit,
            script.measure_language().to_owned(),
        );
        if let Some(ed) = self
            .transcript_editor
            .as_mut()
            .filter(|ed| ed.task_id == *id)
        {
            if ed.search_lang != oneasr_core::i18n::ui_lang() {
                ed.search_lang = oneasr_core::i18n::ui_lang();
                ed.search_input.update(cx, |s, cx| {
                    s.set_placeholder(t(L::TR_SEARCH_PLACEHOLDER), window, cx)
                });
                ed.replace_input.update(cx, |s, cx| {
                    s.set_placeholder(t(L::TR_REPLACE_PLACEHOLDER), window, cx)
                });
            }
            let reset = std::mem::take(&mut ed.reset_history);
            let changed = reset || ed.synced_text != text;
            if changed {
                if preserve && !reset {
                    ed.history.change(&ed.synced_text, text);
                } else {
                    ed.history = TranscriptHistory::new(text);
                }
                ed.synced_text = text.to_owned();
                ed.state.update(cx, |s, cx| {
                    if preserve && !reset {
                        s.replace_all(text.to_owned(), window, cx)
                    } else {
                        s.set_value(text.to_owned(), window, cx)
                    }
                });
                ed.cursor_line = ed.state.read(cx).cursor_position().line as usize;
            }
            if ed.search_open {
                let ink = crate::design::ink(cx);
                if changed || ed.search_colors != Some((ink.accent, ink.warn)) {
                    ed.sync_search_decorations(cx);
                }
            }
            if changed || ed.synced_budget != budget {
                if ed.synced_budget != budget {
                    ed.len_input
                        .update(cx, |s, cx| s.set_value(budget.0.to_string(), window, cx));
                }
                ed.synced_budget = budget;
                ed.sync_decorations();
            }
            return;
        }
        let state = cx.new(|cx| {
            EditorState::new(window, cx)
                .line_number(true)
                .soft_wrap(true)
                .folding(false)
                .auto_close(false)
                .searchable(false)
                .default_value(text.to_owned())
        });
        let search_decorations = state.update(cx, |s, cx| {
            s.create_range_decorations_collection(Vec::new(), cx)
        });
        let rows = Rc::new(RefCell::new(HashSet::new()));
        state.update(cx, |s, cx| {
            s.create_line_decorations_collection(
                Rc::new(OverBudgetLineProvider { rows: rows.clone() }),
                cx,
            );
        });
        let change = cx.subscribe(&state, |this, state, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change)
                && this
                    .transcript_editor
                    .as_ref()
                    .is_some_and(|ed| ed.state == state)
            {
                this.sync_from_transcript_editor(cx);
            }
        });
        let observe = cx.observe(&state, |this, state, cx| {
            // 光标闪烁也会触发观察者，仅跨行才刷新页脚。
            let line = state.read(cx).cursor_position().line as usize;
            if let Some(ed) = &mut this.transcript_editor
                && ed.state == state
                && ed.cursor_line != line
            {
                ed.cursor_line = line;
                cx.notify();
            }
        });
        let len_input =
            cx.new(|cx| InputState::new(window, cx).default_value(budget.0.to_string()));
        let sub = cx.subscribe_in(
            &len_input,
            window,
            |this, input, event: &InputEvent, window, cx| {
                if !matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    return;
                }
                let Some(ed) = this
                    .transcript_editor
                    .as_ref()
                    .filter(|ed| ed.len_input == *input)
                else {
                    return;
                };
                let Some(st) = this
                    .queue
                    .match_selected_task()
                    .filter(|t| t.id == ed.task_id)
                    .and_then(|t| t.script())
                else {
                    return;
                };
                let lang = st.measure_language().to_owned();
                let chars = st.is_char_based();
                let value = input.read(cx).value();
                if let Ok(n) = value.trim().parse::<u32>()
                    && value.as_ref() != ed.synced_budget.0.to_string()
                {
                    this.set_transcript_custom_limit(n, &lang, chars, cx);
                }
                let canonical = this.transcript_rule(chars).budget(&lang).limit.to_string();
                if value.as_ref() != canonical {
                    input.update(cx, |s, cx| s.set_value(canonical, window, cx));
                }
            },
        );
        let search_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(t(L::TR_SEARCH_PLACEHOLDER)));
        let replace_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(t(L::TR_REPLACE_PLACEHOLDER)));
        let search_sub = cx.subscribe(&search_input, |this, input, event: &InputEvent, cx| {
            if !this
                .transcript_editor
                .as_ref()
                .is_some_and(|ed| ed.search_open && ed.search_input == input)
            {
                return;
            }
            match event {
                InputEvent::Change => this.sync_transcript_search_query(cx),
                InputEvent::PressEnter { shift, .. } => this.navigate_transcript_search(*shift, cx),
                InputEvent::Focus | InputEvent::Blur => cx.notify(),
            }
        });
        let replace_sub = cx.subscribe_in(
            &replace_input,
            window,
            |this, input, event: &InputEvent, window, cx| {
                if !this
                    .transcript_editor
                    .as_ref()
                    .is_some_and(|ed| ed.search_open && ed.replace_input == *input)
                {
                    return;
                }
                match event {
                    InputEvent::PressEnter { secondary, .. } => {
                        this.replace_transcript_matches(*secondary, window, cx)
                    }
                    InputEvent::Focus | InputEvent::Blur => cx.notify(),
                    _ => {}
                }
            },
        );
        let mut ed = TranscriptEditorState {
            search_decorations,
            search_colors: None,
            search_input,
            replace_input,
            search_open: false,
            search_replace: false,
            search_case_sensitive: false,
            search_lang: oneasr_core::i18n::ui_lang(),
            _search_sub: search_sub,
            _replace_sub: replace_sub,
            len_input,
            _len_sub: sub,
            geometry: Default::default(),
            guide_hover: false,
            guide_drag: None,
            task_id: id.clone(),
            cursor_line: state.read(cx).cursor_position().line as usize,
            state,
            over_budget_rows: rows,
            history: TranscriptHistory::new(text),
            synced_text: text.to_owned(),
            reset_history: false,
            synced_budget: budget,
            _change_sub: change,
            _observe_sub: observe,
        };
        ed.sync_decorations();
        self.transcript_editor = Some(ed);
    }

    pub(crate) fn is_transcript_search_open(&self) -> bool {
        self.transcript_editor
            .as_ref()
            .is_some_and(|ed| ed.search_open)
    }

    pub(crate) fn open_transcript_search(
        &mut self,
        replace: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ensure_transcript_editor(window, cx);
        let Some(task) = self.match_selected_task() else {
            return;
        };
        let locked = task.status.locks_transcript_actions();
        let Some(ed) = &mut self.transcript_editor else {
            return;
        };
        ed.search_open = true;
        ed.search_replace = replace && !locked;
        let sel = ed.state.read(cx).selected_value();
        if !sel.is_empty() && !sel.contains(['\r', '\n']) {
            ed.search_input
                .update(cx, |s, cx| s.set_value(sel, window, cx));
        }
        let input = if ed.search_replace && !ed.search_input.read(cx).value().is_empty() {
            &ed.replace_input
        } else {
            &ed.search_input
        };
        input.update(cx, |s, cx| {
            s.focus(window, cx);
            s.select_all(window, cx);
        });
        self.sync_transcript_search_query(cx);
    }

    pub(crate) fn close_transcript_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let return_to_editor = self.transcript_editor.as_ref().is_some_and(|ed| {
            ed.state.read(cx).focus_handle(cx).is_focused(window)
                || ed.search_input.read(cx).focus_handle(cx).is_focused(window)
                || ed
                    .replace_input
                    .read(cx)
                    .focus_handle(cx)
                    .is_focused(window)
        });
        if let Some(ed) = &mut self.transcript_editor {
            ed.search_open = false;
            ed.search_decorations.clear(cx);
            ed.state.update(cx, |s, cx| {
                s.close_search(cx);
                if return_to_editor {
                    s.focus(window, cx);
                }
            });
            cx.notify();
        }
    }

    pub(crate) fn sync_transcript_search_query(&mut self, cx: &mut Context<Self>) {
        if let Some(ed) = &mut self.transcript_editor
            && ed.search_open
        {
            let query = ed.search_input.read(cx).value().to_string();
            ed.state.update(cx, |s, cx| {
                s.set_search_query(query, !ed.search_case_sensitive, cx)
            });
            ed.sync_search_decorations(cx);
            cx.notify();
        }
    }

    pub(crate) fn navigate_transcript_search(&mut self, previous: bool, cx: &mut Context<Self>) {
        if let Some(ed) = &mut self.transcript_editor
            && ed.search_open
        {
            ed.state.update(cx, |s, cx| {
                if previous {
                    s.previous_search_match(cx)
                } else {
                    s.next_search_match(cx)
                }
            });
            ed.sync_search_decorations(cx);
            cx.notify();
        }
    }

    pub(crate) fn replace_transcript_matches(
        &mut self,
        all: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ed) = &self.transcript_editor else {
            return;
        };
        if !ed.search_open
            || !ed.search_replace
            || !self
                .match_selected_task()
                .is_some_and(|t| t.id == ed.task_id && !t.status.locks_transcript_actions())
        {
            return;
        }
        let replacement = ed.replace_input.read(cx).value();
        if ed.state.update(cx, |s, cx| {
            if all {
                s.replace_all_search_matches(&replacement, window, cx) > 0
            } else {
                s.replace_current_search_match(&replacement, window, cx)
            }
        }) {
            self.sync_from_transcript_editor(cx);
            cx.notify();
        }
    }

    pub(super) fn sync_from_transcript_editor(&mut self, cx: &mut Context<Self>) {
        let Some(ed) = &mut self.transcript_editor else {
            return;
        };
        if ed.search_open {
            ed.sync_search_decorations(cx);
        }
        let text = ed.state.read(cx).value();
        if ed.synced_text == text.as_ref() {
            return;
        }
        let Some(script) = self
            .queue
            .find_task_mut(&ed.task_id)
            .filter(|t| !t.status.locks_transcript_actions())
            .and_then(|t| t.script_mut())
        else {
            return;
        };
        if script.text() != ed.synced_text {
            return;
        }
        ed.history.change(&ed.synced_text, text.as_ref());
        ed.synced_text = text.to_string();
        ed.cursor_line = ed.state.read(cx).cursor_position().line as usize;
        script.set_text(ed.synced_text.clone());
        ed.synced_budget.1 = script.measure_language().to_owned();
        ed.sync_decorations();
        cx.notify();
    }

    pub(crate) fn jump_next_over_budget_line(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        crate::app::note_activation();
        let Some(ed) = &mut self.transcript_editor else {
            return;
        };
        let mut rows: Vec<_> = ed.over_budget_rows.borrow().iter().copied().collect();
        rows.sort_unstable();
        let current = ed.state.read(cx).cursor_position().line as usize;
        if let Some(row) = next_over_budget_row(&rows, current) {
            ed.state.update(cx, |s, cx| {
                s.set_cursor_position(Position::new(row as u32, 0), window, cx)
            });
            ed.cursor_line = row;
            cx.notify();
        }
    }

    // 即使新文件与编辑区文字相同，也不能把旧文件的撤销历史带过去。
    fn reset_script_history(&mut self, id: &str) {
        if let Some(ed) = &mut self.transcript_editor
            && ed.task_id == id
        {
            ed.reset_history = true;
        }
    }

    pub(crate) fn attach_transcript(&mut self, id: &str, path: PathBuf, cx: &mut Context<Self>) {
        self.transcript_editor_preserve_undo = false;
        let effects = self.queue.attach_transcript(id, path);
        // 挂上了就把文稿页选中停在这条上：切过去立刻能继续处理这份原稿。
        if effects.save_queue {
            self.reset_script_history(id);
            self.queue.set_match_selected(Some(id.to_owned()));
        }
        self.apply_effects(effects, cx);
    }

    /// 更换文稿：当前原稿有未保存修改时先确认（更换没有撤销快照，
    /// 不确认就会静默吞掉编辑结果）。
    pub(crate) fn replace_transcript_for(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.request_replace(id, None, window, cx);
    }

    pub(crate) fn attach_dropped_transcript(
        &mut self,
        id: &str,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_match(id, cx);
        self.request_replace(id, Some(path), window, cx);
    }

    fn request_replace(
        &mut self,
        id: &str,
        path: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .queue
            .find_task(id)
            .is_some_and(|t| t.status.locks_transcript_actions())
        {
            self.apply_effects(
                AppEffects::notice(Notice::warn(crate::i18n::t(L::TR_EDIT_LOCKED))),
                cx,
            );
            return;
        }
        self.sync_from_transcript_editor(cx);
        let dirty = self
            .queue
            .find_task(id)
            .and_then(|t| t.script())
            .is_some_and(|script| script.dirty());
        if dirty {
            self.present_confirm(
                window,
                cx,
                Confirm {
                    kind: ConfirmKind::ReplaceTranscript {
                        task: id.to_owned(),
                        path,
                    },
                    title: crate::i18n::t(L::TR_REPLACE_TITLE).to_owned(),
                    body: crate::i18n::t(L::TR_REPLACE_DESC).to_owned(),
                    primary: crate::i18n::t(L::TR_REPLACE_OK).to_owned(),
                    secondary: None,
                    cancel: crate::i18n::t(L::HISTORY_EXPORT_CANCEL).to_owned(),
                    primary_danger: true,
                    secondary_danger: false,
                },
            );
            return;
        }
        if let Some(path) = path {
            self.attach_transcript(id, path, cx)
        } else {
            self.pick_transcript(id, cx)
        }
    }

    pub(crate) fn pick_transcript(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.picking {
            return;
        }
        self.picking = true;
        self.apply_effects(
            AppEffects::command(AppCommand::PickTranscript { id: id.to_owned() }),
            cx,
        );
    }

    pub(crate) fn remove_transcript(&mut self, id: &str, cx: &mut Context<Self>) {
        self.transcript_editor_preserve_undo = false;
        let effects = self.queue.remove_transcript(id, Instant::now());
        self.apply_effects(effects, cx);
    }

    pub(crate) fn smart_break(&mut self, id: &str, cx: &mut Context<Self>) {
        self.sync_from_transcript_editor(cx);
        let Some(st) = self.queue.find_task(id).and_then(|task| task.script()) else {
            return;
        };
        let effects = self
            .queue
            .prepare_smart_break(id, self.transcript_budget_for(st).limit);
        self.apply_effects(effects, cx);
    }

    pub(crate) fn request_polish(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(confirm) = self.queue.request_polish(id) {
            self.present_confirm(window, cx, confirm);
        }
    }

    pub(super) fn polish_now(&mut self, id: &str, cx: &mut Context<Self>) {
        self.transcript_editor_preserve_undo = self.match_selected_id() == Some(id);
        let effects = self.queue.polish_now(id);
        self.apply_effects(effects, cx);
    }

    pub(crate) fn reread_transcript(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.queue.reread_transcript(id) {
            RereadOutcome::Confirm(confirm) => self.present_confirm(window, cx, confirm),
            RereadOutcome::Effects(effects) => {
                if effects.notice.is_none() {
                    self.reset_script_history(id);
                }
                self.transcript_editor_preserve_undo = false;
                self.apply_effects(effects, cx);
            }
            RereadOutcome::Noop => {}
        }
    }

    pub(super) fn reread_transcript_now(&mut self, id: &str, cx: &mut Context<Self>) {
        self.transcript_editor_preserve_undo = false;
        let effects = self.queue.reread_transcript_now(id);
        if effects.notice.is_none() {
            self.reset_script_history(id);
        }
        self.apply_effects(effects, cx);
    }

    pub(crate) fn save_transcript(&mut self, id: &str, cx: &mut Context<Self>) {
        self.sync_from_transcript_editor(cx);
        let effects = self.queue.save_transcript(id);
        self.apply_effects(effects, cx);
    }
}
#[cfg(test)]
mod tests {
    use super::{HistoryOp, RereadOutcome, TranscriptHistory, broken_text};

    #[test]
    fn transcript_history_repeated_endpoints_and_branch() {
        use HistoryOp::{Redo, Undo};
        let mut h = TranscriptHistory::new("a");
        assert!(!h.can_undo && !h.can_redo);
        for (old, new) in [("a", "b"), ("b", "a"), ("a", "b")] {
            h.change(old, new);
            assert!(h.can_undo && !h.can_redo);
        }
        for (op, old, new, undo, redo) in [
            (Undo, "b", "a", true, true),
            (Undo, "a", "b", true, true),
            (Undo, "b", "a", false, true),
            (Redo, "a", "b", true, true),
            (Redo, "b", "a", true, true),
            (Redo, "a", "b", true, false),
            (Undo, "b", "a", true, true),
        ] {
            h.pending_history = Some(op);
            h.change(old, new);
            assert_eq!((h.can_undo, h.can_redo), (undo, redo));
        }
        h.change("a", "c");
        assert!(h.can_undo && !h.can_redo);
    }
    use crate::app::NoticeKind;
    use crate::app::confirm::ConfirmKind;
    use crate::app::queue::QueueState;
    use crate::app::task::{StagedTranscript, Task, TaskStatus};
    use oneasr_core::transcript::{Transcript, TranscriptKind};
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    fn task_with_script(id: &str, path: PathBuf, text: &str) -> Task {
        let mut task = Task::from_path(PathBuf::from(format!("{id}.wav")), "zh");
        task.id = id.to_owned();
        task.page = crate::app::task::TaskPageKind::Script;
        task.transcript = Some(StagedTranscript::from_core(
            &Transcript {
                text: text.into(),
                kind: TranscriptKind::Plain,
                original: text.into(),
                encoding: None,
            },
            Some(path),
        ));
        task
    }

    #[test]
    fn smart_break_splits_only_long_lines() {
        let input = "大家好，今天我想聊聊我们团队最近在做的一个事情，就是把整个音频转写流程从原来的方案迁移到全新的架构上，中间踩了不少坑\n第三行：短句。";
        let out = broken_text(input, "zh", 22);
        assert!(
            out.lines().count() > input.lines().count(),
            "长行没有被拆开: {out}"
        );
        assert!(out.contains("第三行：短句。"), "短行被改动了: {out}");

        let strip = |s: &str| s.chars().filter(|c| *c != '\n').collect::<String>();
        assert_eq!(strip(&out), strip(input), "断句改动了正文内容");
    }

    #[test]
    fn smart_break_is_idempotent() {
        let input = "第一句很短。\n第二句也很短。";
        let once = broken_text(input, "zh", 22);
        assert_eq!(once, input);
        assert_eq!(broken_text(&once, "zh", 22), once);
    }

    #[test]
    fn reread_asks_confirm_only_when_script_is_dirty() {
        let dir = std::env::temp_dir().join(format!("oneasr-reread-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let path = dir.join("script.txt");
        std::fs::write(&path, "磁盘内容\n").expect("write");

        let mut q = QueueState::default();
        q.tasks.push(task_with_script("t1", path.clone(), "旧内存"));

        match q.reread_transcript("t1") {
            RereadOutcome::Effects(_) => {
                assert_eq!(q.tasks()[0].script().map(|s| s.text()), Some("磁盘内容"));
            }
            _ => panic!("未改动的文稿应直接重读"),
        }

        q.tasks[0].script_mut().unwrap().set_text("已修改".into());
        match q.reread_transcript("t1") {
            RereadOutcome::Confirm(confirm) => {
                assert_eq!(
                    confirm.kind,
                    ConfirmKind::RereadTranscript { task: "t1".into() }
                );
            }
            _ => panic!("有未保存改动时重读必须弹确认"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_transcript_refuses_locked_rows() {
        let mut q = QueueState::default();
        let mut t = task_with_script("t1", PathBuf::from("a.txt"), "第一行");
        t.status = TaskStatus::Queued;
        q.tasks.push(t);

        let fx = q.save_transcript("t1");
        assert_eq!(fx.notice.as_ref().map(|n| n.kind), Some(NoticeKind::Warn));
    }

    #[test]
    fn cross_page_remove_script_undo_restores_only_that_row() {
        let t0 = Instant::now();
        let mut a = Task::from_path(PathBuf::from("a.wav"), "zh");
        a.id = "a.wav".to_owned();
        a.status = TaskStatus::Processing;
        let b = task_with_script("b.wav", PathBuf::from("b.txt"), "台词");
        let mut q = QueueState::default();
        q.tasks = vec![a, b];
        q.select("a.wav");
        q.select_match("b.wav");

        let _ = q.remove_transcript("b.wav", t0);
        assert!(
            q.find_task("b.wav").is_some_and(
                |t| !t.has_script() && t.page_kind() == crate::app::task::TaskPageKind::Script
            ),
            "移除后保留未配对的文稿匹配任务"
        );

        // 交错：行本身开始跑、另一行跑完，用户新增一行并改了自动页选中。
        q.tasks[0].status = TaskStatus::Done;
        if let Some(row) = q.find_task_mut("b.wav") {
            row.status = TaskStatus::Processing;
        }
        let mut c = Task::from_path(PathBuf::from("c.wav"), "zh");
        c.id = "c.wav".to_owned();
        q.tasks.push(c);
        q.select("c.wav");

        let _ = q.undo_last(t0 + Duration::from_secs(1), Some("b.wav"));
        let restored = q.find_task("b.wav").expect("被改行必须还在");
        assert!(restored.has_script(), "撤销应把文稿恢复到这一行");
        assert_eq!(
            restored.status,
            TaskStatus::Processing,
            "撤销只恢复文稿，不该把这行期间的进度打回待处理"
        );
        assert_eq!(
            q.find_task("a.wav").map(|t| t.status),
            Some(TaskStatus::Done),
            "另一行的新进度不能被撤销覆盖"
        );
        assert_eq!(
            q.selected_id(),
            Some("c.wav"),
            "期间在自动页新选的行不该被撤销写回旧选中"
        );
        assert_eq!(
            q.match_selected_id(),
            Some("b.wav"),
            "文稿恢复后匹配页选相应回到这一行"
        );
    }

    #[test]
    fn over_budget_rows_preserve_blank_lines_and_language_units() {
        let text = "甲\n\n你好啊\n乙\n再见啦\n";
        assert_eq!(super::over_budget_rows(text, "zh", 2), [2, 4]);
        assert_eq!(super::over_budget_rows("a b\nc d e\n", "en", 2), [1]);
    }
    #[test]
    fn next_over_budget_row_wraps_after_last() {
        assert_eq!(super::next_over_budget_row(&[], 1), None);
        assert_eq!(super::next_over_budget_row(&[2, 5, 7], 3), Some(5));
        assert_eq!(super::next_over_budget_row(&[2, 5, 7], 5), Some(7));
        assert_eq!(super::next_over_budget_row(&[2, 5, 7], 7), Some(2));
    }
}

#[cfg(test)]
mod rule_tests {
    use super::{SubtitleLengthPreset, TranscriptLengthRule};
    #[test]
    fn transcript_custom_normalizes_after_clamping() {
        use TranscriptLengthRule::*;
        assert_eq!(
            TranscriptLengthRule::normalized(16, "zh", true),
            Preset(SubtitleLengthPreset::Short)
        );
        assert_eq!(TranscriptLengthRule::normalized(18, "zh", true), Custom(18));
        assert_eq!(
            TranscriptLengthRule::normalized(99, "en", false),
            Custom(60)
        );
        assert_eq!(TranscriptLengthRule::normalized(0, "zh", true), Custom(4));
    }
}

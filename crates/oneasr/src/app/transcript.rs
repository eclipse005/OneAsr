use std::path::PathBuf;
use std::time::Instant;

use gpui_kit::*;

use crate::app::confirm::{Confirm, ConfirmKind};
use crate::app::effects::{AppCommand, AppEffects};
use crate::app::queue::{QueueState, UndoKind};
use crate::app::{Notice, OneAsrApp, UndoState};
use crate::i18n::L;

pub(crate) struct GuideDrag {
    pub start_offset: f32,
    pub start_x: f32,
    pub unit: f32,
}

pub(crate) fn broken_text(input: &str, lang: &str, preset: &str) -> String {
    oneasr_core::sentence_boundary::break_long_lines(input, lang, preset)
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
            removed: 0,
            kind: UndoKind::Script,
            at: now,
        });
        AppEffects::notify().with_save_queue()
    }

    pub(crate) fn prepare_smart_break(&self, id: &str, preset: &str) -> AppEffects {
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
                preset: preset.to_owned(),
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

    pub(crate) fn commit_transcript_line(&mut self, id: &str, index: usize, value: String) {
        if let Some(task) = self.find_task_mut(id)
            && !task.status.locks_transcript_actions()
            && let Some(st) = task.script_mut()
        {
            st.set_line(index, value);
        }
    }

    pub(crate) fn save_transcript(&mut self, id: &str) -> (bool, AppEffects) {
        let locked = self
            .find_task(id)
            .is_none_or(|t| t.status.locks_transcript_actions());
        if locked {
            return (
                false,
                AppEffects::notice(Notice::warn(crate::i18n::t(L::TR_EDIT_LOCKED))),
            );
        }
        let outcome = self
            .find_task_mut(id)
            .and_then(|t| t.script_mut())
            .map(|st| st.save());
        match outcome {
            Some(Ok(())) => (
                true,
                AppEffects::notice(Notice::ok(crate::i18n::t(L::TR_SAVED)))
                    .with_beep(crate::sfx::Sfx::Click),
            ),
            Some(Err(err)) => (false, AppEffects::notice(Notice::error(err))),
            None => (
                false,
                AppEffects::notice(Notice::warn(crate::i18n::t(L::TR_SAVE_NO_PATH))),
            ),
        }
    }
}

impl OneAsrApp {
    pub(super) fn is_editing_task(&self, id: &str) -> bool {
        self.transcript_edit
            .as_ref()
            .is_some_and(|(task_id, _, _)| task_id == id)
    }

    pub(crate) fn attach_transcript(&mut self, id: &str, path: PathBuf, cx: &mut Context<Self>) {
        if self.is_editing_task(id) {
            self.transcript_edit = None;
            self.edit_sub = None;
        }
        // 换了文稿量尺就可能变（字↔词、预算不同）：旧像素偏移作废，回到本页预算。
        self.clear_transcript_guide();
        let effects = self.queue.attach_transcript(id, path);
        // 挂上了就把文稿页选中停在这条上：切过去立刻能继续处理这份原稿。
        if self.queue.find_task(id).is_some_and(|t| t.has_script()) {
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
        self.pick_transcript(id, cx);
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
        if self.is_editing_task(id) {
            self.transcript_edit = None;
            self.edit_sub = None;
        }
        self.clear_transcript_guide();
        let effects = self.queue.remove_transcript(id, Instant::now());
        self.apply_effects(effects, cx);
    }

    pub(crate) fn smart_break(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.is_editing_task(id) {
            self.commit_transcript_line(cx);
        }
        let preset = self.settings.current().subtitle_length_preset.clone();
        let effects = self.queue.prepare_smart_break(id, &preset);
        self.apply_effects(effects, cx);
    }

    pub(crate) fn request_polish(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(confirm) = self.queue.request_polish(id) {
            self.present_confirm(window, cx, confirm);
        }
    }

    pub(super) fn polish_now(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.is_editing_task(id) {
            self.cancel_transcript_line(cx);
        }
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
                self.clear_transcript_guide();
                self.apply_effects(effects, cx);
            }
            RereadOutcome::Noop => {}
        }
    }

    pub(super) fn reread_transcript_now(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.is_editing_task(id) {
            self.cancel_transcript_line(cx);
        }
        self.clear_transcript_guide();
        let effects = self.queue.reread_transcript_now(id);
        self.apply_effects(effects, cx);
    }

    pub(crate) fn begin_edit_transcript_line(
        &mut self,
        id: &str,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.transcript_edit.is_some() {
            self.commit_transcript_line(cx);
        }
        let Some((locked, line)) = self.queue.find_task(id).and_then(|t| {
            t.script().map(|st| {
                (
                    t.status.locks_transcript_actions(),
                    st.text().lines().nth(index).unwrap_or("").to_owned(),
                )
            })
        }) else {
            return;
        };
        if locked {
            self.apply_effects(
                AppEffects::notice(Notice::warn(crate::i18n::t(L::TR_EDIT_LOCKED))),
                cx,
            );
            return;
        }
        let state = cx
            .new(|cx| gpui_kit::component::input::InputState::new(window, cx).default_value(line));
        let sub = cx.subscribe_in(&state, window, |this, _, event, _, cx| {
            use gpui_kit::component::input::InputEvent;
            if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                this.commit_transcript_line(cx);
            }
        });
        self.edit_sub = Some(sub);
        self.transcript_edit = Some((id.to_owned(), index, state));
        cx.notify();
    }

    pub(crate) fn commit_transcript_line(&mut self, cx: &mut Context<Self>) {
        let Some((id, index, state)) = self.transcript_edit.take() else {
            return;
        };
        self.edit_sub = None;
        let value = state.read(cx).value().trim().to_owned();
        self.queue.commit_transcript_line(&id, index, value);
        cx.notify();
    }

    pub(crate) fn cancel_transcript_line(&mut self, cx: &mut Context<Self>) {
        if self.transcript_edit.take().is_some() {
            self.edit_sub = None;
            cx.notify();
        }
    }

    pub(crate) fn copy_transcript_line(&mut self, text: &str, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
        self.notice = Some(Notice::ok(crate::i18n::t(L::TR_LINE_COPIED).to_owned()));
        cx.notify();
    }

    pub(crate) fn save_transcript(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.is_editing_task(id) {
            self.commit_transcript_line(cx);
        }
        let (clear_edit, effects) = self.queue.save_transcript(id);
        if clear_edit {
            self.transcript_edit = None;
            self.edit_sub = None;
        }
        self.apply_effects(effects, cx);
    }

    /// 参考线偏移是按当前任务的量尺（字/词预算）拖出来的像素值：切任务或
    /// 换文稿后量尺可能完全不同，必须清掉回预算线，不能把中文任务拖出的
    /// 字像素带到英文任务上。
    pub(crate) fn clear_transcript_guide(&mut self) {
        self.transcript_guide = None;
        self.transcript_guide_drag = None;
        self.transcript_guide_hover = false;
    }

    pub(crate) fn transcript_guide(&self) -> Option<f32> {
        self.transcript_guide
    }

    pub(crate) fn is_dragging_guide(&self) -> bool {
        self.transcript_guide_drag.is_some()
    }

    pub(crate) fn is_hovering_guide(&self) -> bool {
        self.transcript_guide_hover
    }

    pub(crate) fn set_guide_hover(&mut self, hovered: bool, cx: &mut Context<Self>) {
        if self.transcript_guide_hover != hovered {
            self.transcript_guide_hover = hovered;
            cx.notify();
        }
    }

    pub(crate) fn start_guide_drag(
        &mut self,
        start_offset: f32,
        start_x: f32,
        unit: f32,
        cx: &mut Context<Self>,
    ) {
        self.transcript_guide_drag = Some(GuideDrag {
            start_offset,
            start_x,
            unit,
        });
        cx.notify();
    }

    pub(crate) fn move_guide_drag(
        &mut self,
        pressed_left: bool,
        now_x: f32,
        snap: impl FnOnce(f32, f32) -> f32,
        cx: &mut Context<Self>,
    ) {
        let Some(drag) = self.transcript_guide_drag.as_mut() else {
            return;
        };
        if !pressed_left {
            self.transcript_guide_drag = None;
            cx.notify();
            return;
        }
        let snapped = snap(drag.start_offset + (now_x - drag.start_x), drag.unit);
        if self.transcript_guide != Some(snapped) {
            self.transcript_guide = Some(snapped);
            cx.notify();
        }
    }

    pub(crate) fn end_guide_drag(&mut self, cx: &mut Context<Self>) {
        if self.transcript_guide_drag.take().is_some() {
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{RereadOutcome, broken_text};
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
        let out = broken_text(input, "zh", "standard");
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
        let once = broken_text(input, "zh", "standard");
        assert_eq!(once, input);
        assert_eq!(broken_text(&once, "zh", "standard"), once);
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

        q.commit_transcript_line("t1", 0, "已修改".into());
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

        let (clear, fx) = q.save_transcript("t1");
        assert!(!clear);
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
}

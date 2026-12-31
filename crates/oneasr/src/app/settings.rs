use std::path::PathBuf;

use gpui_kit::*;
use oneasr_core::ModelId;
use oneasr_core::settings::Settings;

use crate::app::confirm::{Confirm, ConfirmKind};
use crate::app::effects::{AppCommand, AppEffects};
use crate::app::{Notice, OneAsrApp};
use crate::i18n::{L, ShortcutPlatform};
use crate::keymap;
use crate::ui::setup::SetupState;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum UpdateState {
    Idle,
    Checking,
    UpToDate,
    Available { tag: String, url: String },
    Failed(oneasr_core::update::UpdateError),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum KeybindingFeedback {
    Problem(keymap::OverrideProblem),
    Conflict { with: &'static str, chord: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirTarget {
    Output,
    Model(ModelId),
}

impl DirTarget {
    pub fn label(self) -> &'static str {
        match self {
            DirTarget::Model(id) => id.label(oneasr_core::i18n::ui_lang()),
            DirTarget::Output => crate::i18n::t(L::S_OUTPUT_DIR),
        }
    }

    /// 控件 ElementId 用的稳定后缀：不跟界面语言走，测试与焦点定位都靠它。
    pub(crate) fn slug(self) -> String {
        match self {
            DirTarget::Output => "output".to_owned(),
            DirTarget::Model(id) => format!("model-{}", id.as_str()),
        }
    }
}

pub(super) fn apply_dir_pick(settings: &mut Settings, target: DirTarget, path: PathBuf) {
    match target {
        DirTarget::Output => {
            settings.output_dir = path;
            settings.save_next_to_source = false;
        }
        DirTarget::Model(id) => settings.set_model_dir(id, path),
    }
}

pub(super) fn settings_load_failed(report: &oneasr_core::SettingsLoadReport) -> bool {
    report.read_error.is_some() || report.parse_error.is_some()
}

pub(super) fn log_settings_report(report: &oneasr_core::SettingsLoadReport) {
    if !report.is_notable() {
        return;
    }
    let path = report
        .config_path
        .as_ref()
        .map_or_else(|| "<none>".to_string(), |p| p.display().to_string());
    let mut line = format!("settings load report: path={path} found={}", report.found);
    if let Some(e) = &report.read_error {
        line.push_str(&format!(" read_error={e}"));
    }
    if let Some(e) = &report.parse_error {
        line.push_str(&format!(" parse_error={e}"));
    }
    if !report.repairs.is_empty() {
        line.push_str(&format!(" repairs={:?}", report.repairs));
    }
    crate::crashlog::log_warn(line);
}

fn restore_saved_settings(current: &mut Settings, saved: &Settings) {
    *current = saved.clone();
}

pub(crate) struct SettingsState {
    current: Settings,
    snapshot: Settings,
    dirty: bool,
    update: UpdateState,
}

/// 一次「改＋存」事务的成功结局：除通知外一切归 `transact` 所有。
struct TransactOutcome {
    notice: Option<Notice>,
}

impl TransactOutcome {
    fn notice(notice: Notice) -> Self {
        Self {
            notice: Some(notice),
        }
    }

    fn silent() -> Self {
        Self { notice: None }
    }
}

impl SettingsState {
    pub(crate) fn load() -> (Self, Option<Notice>) {
        let (settings, report) = Settings::load_with_report();
        log_settings_report(&report);
        oneasr_core::i18n::set_ui_lang(settings.resolved_ui_language());
        let notice = settings_load_failed(&report)
            .then(|| Notice::warn(crate::i18n::t(L::SETTINGS_LOAD_FAILED)));
        (Self::from_settings(settings), notice)
    }

    pub(crate) fn from_settings(settings: Settings) -> Self {
        #[cfg(test)]
        crate::app::pin_test_data_root();
        Self {
            snapshot: settings.clone(),
            current: settings,
            dirty: false,
            update: UpdateState::Idle,
        }
    }

    pub(crate) fn current(&self) -> &Settings {
        &self.current
    }

    pub(crate) fn snapshot(&self) -> &Settings {
        &self.snapshot
    }

    pub(crate) fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub(crate) fn update_state(&self) -> &UpdateState {
        &self.update
    }

    pub(crate) fn mutate(&mut self, f: impl FnOnce(&mut Settings)) {
        f(&mut self.current);
        // 真的和已保存快照比：改回原值就等于没改，dirty 必须跟着清掉。
        self.dirty = self.current != self.snapshot;
    }

    pub(crate) fn save_raw(&mut self) -> Result<(), String> {
        self.current.save()?;
        self.snapshot = self.current.clone();
        self.dirty = false;
        Ok(())
    }

    /// 只存设置页自己，不越界替热词页落盘：设置页的成功/失败提示
    /// 不能把另一页没保存的改动一并吞掉或撞成半提交。两页都要存走
    /// `Ctrl+S`（`save_all_dirty`）。
    /// 单独保存快捷键映射：即使设置页有其它未保存改动，也不会顺手把它们一并落盘。
    pub(crate) fn save_keybindings(
        &mut self,
        keybindings: std::collections::BTreeMap<String, String>,
    ) -> (bool, AppEffects) {
        let mut to_save = self.snapshot.clone();
        to_save.keybindings = keybindings.clone();
        let mut effects = AppEffects::notify();
        match to_save.save() {
            Ok(_) => {
                self.snapshot.keybindings = keybindings.clone();
                self.current.keybindings = keybindings;
                effects.beep = Some(crate::sfx::Sfx::Click);
                (
                    true,
                    effects.with_notice(Notice::ok(crate::i18n::t(L::SETTINGS_SAVED_OK))),
                )
            }
            Err(err) => (false, effects.with_notice(Notice::error(err))),
        }
    }

    /// 单独保存全局默认字幕样式引用：与 `save_keybindings` 同口径，不连带提交设置页其它未保存改动。
    pub(crate) fn save_default_style_preset(&mut self, preset_ref: String) -> (bool, AppEffects) {
        let mut to_save = self.snapshot.clone();
        to_save.default_style_preset = preset_ref.clone();
        let effects = AppEffects::notify();
        match to_save.save() {
            Ok(_) => {
                self.snapshot.default_style_preset = preset_ref.clone();
                self.current.default_style_preset = preset_ref;
                (true, effects)
            }
            Err(err) => (false, effects.with_notice(Notice::error(err))),
        }
    }

    pub(crate) fn save(&mut self) -> AppEffects {
        let mut effects = AppEffects::notify();
        let notice = match self.current.save() {
            Ok(_) => {
                self.snapshot = self.current.clone();
                self.dirty = false;
                effects.sync_ui_lang = true;
                effects.sync_theme = Some(self.current.selected_theme.clone());
                effects.sync_worker = true;
                effects.beep = Some(crate::sfx::Sfx::Click);
                Notice::ok(crate::i18n::t(L::SETTINGS_SAVED_OK))
            }
            Err(err) => Notice::error(err),
        };
        effects.with_notice(notice)
    }

    pub(crate) fn discard(&mut self) -> AppEffects {
        restore_saved_settings(&mut self.current, &self.snapshot);
        self.dirty = false;
        let mut effects = AppEffects::notice(Notice::info(crate::i18n::t(L::SETTINGS_DISCARDED)));
        effects.sync_ui_lang = true;
        effects.sync_theme = Some(self.current.selected_theme.clone());
        effects
    }

    pub(crate) fn request_reset_default(&self) -> Confirm {
        Confirm {
            kind: ConfirmKind::ResetSettings,
            title: crate::i18n::t(L::RESET_SETTINGS_TITLE).to_owned(),
            body: crate::i18n::t(L::RESET_SETTINGS_BODY).to_owned(),
            primary: crate::i18n::t(L::RESET_SETTINGS_OK).to_owned(),
            secondary: None,
            cancel: crate::i18n::t(L::HISTORY_EXPORT_CANCEL).to_owned(),
            primary_danger: true,
            secondary_danger: false,
        }
    }

    pub(crate) fn reset_default(&mut self) -> AppEffects {
        let keep_ui = self.current.ui_language.clone();
        self.current = Settings::default();
        self.current.ui_language = keep_ui;
        self.current.normalize();
        self.dirty = true;
        let mut effects = AppEffects::notice(Notice::info(crate::i18n::t(L::DEFAULTS_RESTORED)));
        effects.sync_theme = Some(self.current.selected_theme.clone());
        effects
    }

    /// 改＋存事务的唯一入口：脏标记守卫、改动前备份、保存失败回滚、
    /// 成功后同步 snapshot 与 worker，全部收在这里；调用点只写改动本身
    /// 与成功提示。以前五处各抄一遍这段，漏抄一处就是半截落盘。
    fn transact(
        &mut self,
        beep: bool,
        work: impl FnOnce(&mut Settings) -> TransactOutcome,
    ) -> AppEffects {
        if self.dirty {
            return AppEffects::notice(Notice::save_first());
        }
        let backup = self.current.clone();
        let outcome = work(&mut self.current);
        let mut effects = AppEffects::notify();
        match self.current.save() {
            Ok(_) => {
                self.snapshot = self.current.clone();
                effects.sync_worker = true;
                if beep {
                    effects.beep = Some(crate::sfx::Sfx::Click);
                }
                effects.notice = outcome.notice;
            }
            Err(err) => {
                self.current = backup;
                effects.notice = Some(Notice::error(err));
            }
        }
        effects
    }

    pub(crate) fn apply_dir_pick(&mut self, target: DirTarget, path: PathBuf) -> AppEffects {
        let per_model = matches!(target, DirTarget::Model(_));
        if per_model {
            self.transact(false, |settings| {
                apply_dir_pick(settings, target, path);
                TransactOutcome::notice(Notice::ok(crate::i18n::t(L::PATH_SAVED)))
            })
        } else {
            apply_dir_pick(&mut self.current, target, path);
            self.dirty = true;
            AppEffects::notice(Notice::info(crate::i18n::t(L::PATH_UPDATED)))
        }
    }

    pub(crate) fn reset_model_dir(&mut self, id: ModelId) -> AppEffects {
        self.transact(false, |settings| {
            settings.reset_model_dir(id);
            TransactOutcome::notice(Notice::ok(crate::i18n::t(L::MODELS_DIR_RESET)))
        })
    }

    pub(crate) fn request_reset_model_dir(id: ModelId) -> Confirm {
        Confirm {
            kind: ConfirmKind::ResetModelDir { id },
            title: crate::i18n::t(L::MODELS_RESET_DIR_TITLE).to_owned(),
            body: crate::i18n::t(L::MODELS_RESET_DIR_BODY).to_owned(),
            primary: crate::i18n::t(L::MODELS_RESET_DIR_OK).to_owned(),
            secondary: None,
            cancel: crate::i18n::t(L::HISTORY_EXPORT_CANCEL).to_owned(),
            primary_danger: true,
            secondary_danger: false,
        }
    }

    pub(crate) fn set_default_model(&mut self, id: ModelId) -> AppEffects {
        let asr = id.has_role(oneasr_core::ModelKind::Asr);
        let align = id.has_role(oneasr_core::ModelKind::Align);
        if !asr && !align {
            return AppEffects::default();
        }
        self.transact(true, |settings| {
            // 一个模型可以同时是 ASR 和对齐器：两个位置都设成它。
            if asr {
                settings.select_asr_model(id);
            }
            if align {
                settings.select_aligner_model(id);
            }
            let adjusted = settings.reconcile_language_for_models();
            let ui = settings.resolved_ui_language();
            let msg = crate::i18n::models_default_set(id, adjusted.as_deref(), ui);
            TransactOutcome::notice(Notice::ok(msg))
        })
    }

    pub(crate) fn set_asr_timing(
        &mut self,
        id: oneasr_core::ModelId,
        timing: oneasr_core::settings::AsrTiming,
    ) -> AppEffects {
        if self.current.asr_timing_of(id) == timing {
            return AppEffects::default();
        }
        self.transact(true, |settings| {
            settings.set_asr_timing(id, timing);
            let adjusted = settings.reconcile_language_for_models();
            let notice = adjusted.map(|lang_id| {
                let ui = settings.resolved_ui_language();
                Notice::info(crate::i18n::models_lang_adjusted(&lang_id, ui))
            });
            TransactOutcome { notice }
        })
    }

    pub(crate) fn set_clean_mode(&mut self, id: oneasr_core::ModelId, on: bool) -> AppEffects {
        if self.current.clean_mode_of(id) == on {
            return AppEffects::default();
        }
        self.transact(true, |settings| {
            settings.set_clean_mode_for(id, on);
            TransactOutcome::silent()
        })
    }

    pub(crate) fn apply_setup_draft(&mut self, draft: &SetupState) -> Result<AppEffects, Notice> {
        let apply = |s: &mut Settings| {
            s.language = oneasr_core::lang::normalize_source_language(&draft.language);
            s.output_srt = draft.output_srt;
            s.output_txt = draft.output_txt;
            s.output_vtt = draft.output_vtt;
            s.output_ass = draft.output_ass;
            s.output_lrc = draft.output_lrc;
            s.output_json = draft.output_json;
            s.set_clean_mode_for(draft.asr_base, draft.clean_mode);
            s.select_asr_model(draft.effective_asr());
            let base = draft.effective_asr().asr_base();
            let timing = if draft.native_timestamps && base.has_native_timestamps() {
                oneasr_core::settings::AsrTiming::Builtin
            } else {
                oneasr_core::settings::AsrTiming::Aligner(draft.aligner)
            };
            s.set_asr_timing(base, timing);
            s.reconcile_language_for_models();
        };
        let mut to_save = if self.dirty {
            self.snapshot.clone()
        } else {
            self.current.clone()
        };
        apply(&mut to_save);
        match to_save.save() {
            Ok(_) => {
                self.snapshot = to_save.clone();
                if self.dirty {
                    apply(&mut self.current);
                } else {
                    self.current = to_save;
                }
                let mut effects = AppEffects::notify();
                effects.sync_worker = true;
                Ok(effects)
            }
            Err(err) => Err(Notice::error(err)),
        }
    }

    pub(crate) fn finish_setup(&mut self) -> Result<AppEffects, Notice> {
        let mut to_save = if self.dirty {
            self.snapshot.clone()
        } else {
            self.current.clone()
        };
        to_save.welcome_done = true;
        match to_save.save() {
            Ok(_) => {
                self.snapshot = to_save.clone();
                if self.dirty {
                    self.current.welcome_done = true;
                } else {
                    self.current = to_save;
                }
                Ok(AppEffects::notice(Notice::ok(crate::i18n::t(
                    L::WELCOME_DONE,
                ))))
            }
            Err(err) => Err(Notice::error(err)),
        }
    }

    pub(crate) fn begin_check_update(&mut self) -> AppEffects {
        if self.update == UpdateState::Checking {
            return AppEffects::default();
        }
        self.update = UpdateState::Checking;
        AppEffects::command(AppCommand::CheckUpdate)
    }

    pub(crate) fn apply_update_result(
        &mut self,
        result: Result<oneasr_core::update::UpdateStatus, oneasr_core::update::UpdateError>,
    ) {
        self.update = match result {
            Ok(oneasr_core::update::UpdateStatus::UpToDate(_)) => UpdateState::UpToDate,
            Ok(oneasr_core::update::UpdateStatus::Newer { tag, url }) => {
                UpdateState::Available { tag, url }
            }
            Err(reason) => UpdateState::Failed(reason),
        };
    }

    pub(crate) fn request_clear_task_log() -> Confirm {
        Confirm {
            kind: ConfirmKind::ClearTaskLog,
            title: crate::i18n::t(L::LOG_CLEAR_TITLE).to_owned(),
            body: crate::i18n::t(L::LOG_CLEAR_DESC).to_owned(),
            primary: crate::i18n::t(L::S_LOG_CLEAR).to_owned(),
            secondary: None,
            cancel: crate::i18n::t(L::HISTORY_EXPORT_CANCEL).to_owned(),
            primary_danger: true,
            secondary_danger: false,
        }
    }
}

impl OneAsrApp {
    pub(crate) fn settings(&self) -> &Settings {
        self.settings.current()
    }

    pub(crate) fn settings_dirty(&self) -> bool {
        self.settings.is_dirty()
    }

    pub(crate) fn update_state(&self) -> &UpdateState {
        self.settings.update_state()
    }

    pub(crate) fn copy_config_path(&mut self, cx: &mut Context<Self>) {
        let path = oneasr_core::paths::settings_path().display().to_string();
        let effects = AppEffects::notice(Notice::ok(crate::i18n::t(L::PATH_COPIED)))
            .with_command(AppCommand::CopyClipboard(path));
        self.apply_effects(effects, cx);
    }

    pub(crate) fn check_update(&mut self, cx: &mut Context<Self>) {
        let effects = self.settings.begin_check_update();
        self.apply_effects(effects, cx);
    }

    pub(crate) fn open_release_page(&mut self, url: &str, cx: &mut Context<Self>) {
        self.apply_effects(AppEffects::command(AppCommand::OpenUrl(url.to_owned())), cx);
    }

    pub(crate) fn open_task_log(&mut self, cx: &mut Context<Self>) {
        let path = crate::crashlog::log_path();
        self.apply_effects(AppEffects::command(AppCommand::OpenPath(path)), cx);
    }

    pub(crate) fn reveal_task_log(&mut self, cx: &mut Context<Self>) {
        let path = crate::crashlog::log_path();
        self.apply_effects(AppEffects::command(AppCommand::RevealPath(path)), cx);
    }

    pub(crate) fn copy_task_log_path(&mut self, cx: &mut Context<Self>) {
        let path = crate::crashlog::log_path().display().to_string();
        let effects = AppEffects::notice(Notice::ok(crate::i18n::t(L::PATH_COPIED)))
            .with_command(AppCommand::CopyClipboard(path));
        self.apply_effects(effects, cx);
    }

    pub(crate) fn reveal_config_path(&mut self, cx: &mut Context<Self>) {
        let path = oneasr_core::paths::settings_path();
        self.apply_effects(AppEffects::command(AppCommand::RevealPath(path)), cx);
    }

    pub(crate) fn request_clear_task_log(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.present_confirm(window, cx, SettingsState::request_clear_task_log());
    }

    pub(crate) fn clear_task_log(&mut self, cx: &mut Context<Self>) {
        let path = crate::crashlog::log_path();
        let notice = match std::fs::write(&path, "") {
            Ok(()) => Notice::ok(crate::i18n::t(L::LOG_CLEARED)),
            Err(err) => Notice::error(crate::i18n::log_clear_failed(&err.to_string())),
        };
        self.apply_effects(AppEffects::notice(notice), cx);
    }

    pub(crate) fn update_settings(
        &mut self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut Settings),
    ) {
        self.settings.mutate(f);
        cx.notify();
    }

    pub(crate) fn set_ui_language(&mut self, value: &str, cx: &mut Context<Self>) {
        self.update_settings(cx, |s| s.ui_language = value.to_owned());
        oneasr_core::i18n::set_ui_lang(self.settings.current().resolved_ui_language());
        cx.notify();
    }

    pub(crate) fn settings_save(&mut self, cx: &mut Context<Self>) {
        self.cancel_keybinding_record(cx);
        let effects = self.settings.save();
        self.apply_effects(effects, cx);
    }

    pub(crate) fn settings_discard(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_keybinding_record(cx);
        let effects = self.settings.discard();
        self.apply_effects(effects, cx);
    }

    pub(crate) fn shortcut_sheet_bindings(&self) -> &std::collections::BTreeMap<String, String> {
        self.shortcut_sheet_draft
            .as_ref()
            .unwrap_or(&self.settings().keybindings)
    }

    pub(crate) fn shortcut_sheet_dirty_count(&self) -> usize {
        let Some(draft) = self.shortcut_sheet_draft.as_ref() else {
            return 0;
        };
        let saved = &self.settings().keybindings;
        draft
            .iter()
            .filter(|(k, v)| saved.get(*k) != Some(*v))
            .count()
            + saved.keys().filter(|k| !draft.contains_key(*k)).count()
    }

    pub(crate) fn shortcut_sheet_dirty(&self) -> bool {
        self.shortcut_sheet_draft
            .as_ref()
            .is_some_and(|draft| draft != &self.settings().keybindings)
    }

    fn ensure_shortcut_search_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.shortcut_sheet_search_input.is_some() {
            return;
        }
        let state = cx.new(|cx| {
            gpui_kit::component::input::InputState::new(window, cx)
                .placeholder(crate::i18n::t(L::SC_KB_SEARCH_PH))
        });
        let sub = cx.subscribe_in(&state, window, |this, state, event, _, cx| {
            use gpui_kit::component::input::InputEvent;
            if matches!(event, InputEvent::Change) {
                this.shortcut_sheet_search_query = state.read(cx).value().to_string();
                this.shortcut_sheet_scroll.set_offset(point(px(0.), px(0.)));
                cx.notify();
            }
        });
        self.shortcut_sheet_search_sub = Some(sub);
        self.shortcut_sheet_search_input = Some(state);
    }

    pub(crate) fn open_shortcut_sheet(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.shortcut_sheet_open {
            return;
        }
        self.ensure_shortcut_search_input(window, cx);
        if let Some(input) = &self.shortcut_sheet_search_input {
            input.update(cx, |state, cx| state.set_value("", window, cx));
        }
        self.shortcut_sheet_open = true;
        self.shortcut_sheet_draft = Some(self.settings().keybindings.clone());
        self.shortcut_sheet_tab = crate::ui::shortcuts::ShortcutSheetTab::All;
        self.shortcut_sheet_key_filter = None;
        self.shortcut_sheet_hover = None;
        self.shortcut_sheet_search_query.clear();
        self.shortcut_sheet_scroll.set_offset(point(px(0.), px(0.)));
        self.keybinding_recording = None;
        self.keybinding_feedback = None;
        cx.notify();
    }

    pub(crate) fn toggle_shortcut_sheet(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.shortcut_sheet_open {
            self.close_shortcut_sheet(cx);
        } else {
            self.open_shortcut_sheet(window, cx);
        }
    }

    pub(crate) fn close_shortcut_sheet(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.shortcut_sheet_open {
            return false;
        }
        self.shortcut_sheet_open = false;
        self.shortcut_sheet_draft = None;
        self.shortcut_sheet_key_filter = None;
        self.shortcut_sheet_hover = None;
        self.shortcut_sheet_search_query.clear();
        self.keybinding_recording = None;
        self.keybinding_feedback = None;
        cx.notify();
        true
    }

    pub(crate) fn set_shortcut_sheet_tab(
        &mut self,
        tab: crate::ui::shortcuts::ShortcutSheetTab,
        cx: &mut Context<Self>,
    ) {
        if self.shortcut_sheet_tab == tab {
            return;
        }
        self.shortcut_sheet_tab = tab;
        self.shortcut_sheet_scroll.set_offset(point(px(0.), px(0.)));
        self.keybinding_recording = None;
        self.keybinding_feedback = None;
        cx.notify();
    }

    pub(crate) fn set_shortcut_sheet_hover(
        &mut self,
        id: Option<&'static str>,
        cx: &mut Context<Self>,
    ) {
        if self.shortcut_sheet_hover == id {
            return;
        }
        self.shortcut_sheet_hover = id;
        cx.notify();
    }

    pub(crate) fn clear_shortcut_key_filter(&mut self, cx: &mut Context<Self>) {
        if self.shortcut_sheet_key_filter.take().is_some() {
            self.shortcut_sheet_scroll.set_offset(point(px(0.), px(0.)));
            cx.notify();
        }
    }

    /// 交互键盘上的键帽点击：录制中直接将该键绑定给当前命令（走同一套校验与冲突检测），
    /// 非录制态则切换键位反查筛选。
    pub(crate) fn click_visual_keyboard_key(&mut self, key: &'static str, cx: &mut Context<Self>) {
        let is_modifier = matches!(key, "ctrl" | "cmd" | "alt" | "shift");
        if self.keybinding_recording.is_some() {
            if is_modifier {
                return;
            }
            let chord = keymap::KeyChord {
                key: key.to_owned(),
                ..keymap::KeyChord::default()
            };
            self.apply_recorded_chord(chord, cx);
            return;
        }
        if self.shortcut_sheet_key_filter.as_deref() == Some(key) {
            self.shortcut_sheet_key_filter = None;
        } else {
            self.shortcut_sheet_key_filter = Some(key.to_owned());
        }
        self.shortcut_sheet_hover = None;
        self.shortcut_sheet_scroll.set_offset(point(px(0.), px(0.)));
        cx.notify();
    }

    pub(crate) fn save_shortcut_sheet(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(draft) = self.shortcut_sheet_draft.clone() else {
            return false;
        };
        if draft == self.settings().keybindings {
            self.close_shortcut_sheet(cx);
            return true;
        }
        let (ok, effects) = self.settings.save_keybindings(draft);
        self.apply_effects(effects, cx);
        if ok {
            self.shortcut_sheet_open = false;
            self.shortcut_sheet_draft = None;
            self.keybinding_recording = None;
            self.keybinding_feedback = None;
            cx.notify();
        }
        ok
    }

    pub(crate) fn begin_keybinding_record(
        &mut self,
        id: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.keybinding_recording = Some(id);
        self.keybinding_feedback = None;
        // 根节点负责在捕获阶段吃掉录制按键：把键盘焦点收到根上，
        // 避免点击按钮后焦点留在别处或为空。
        self.focus.focus(window, cx);
        cx.notify();
    }

    pub(crate) fn cancel_keybinding_record(&mut self, cx: &mut Context<Self>) {
        if self.keybinding_recording.take().is_some() || self.keybinding_feedback.take().is_some() {
            cx.notify();
        }
    }

    /// 录制模式下的按键入口：消费所有按键，Esc 取消，修饰键继续等。
    /// 非法或冲突的键位只给提示，不写入设置。
    pub(crate) fn record_keybinding_key(
        &mut self,
        keystroke: &gpui_kit::Keystroke,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.keybinding_recording.is_none() {
            return false;
        }
        if keystroke.key.eq_ignore_ascii_case("escape") {
            self.cancel_keybinding_record(cx);
            return true;
        }
        if keystroke.is_modifier_key() {
            return true;
        }
        if let Some(id) = self.keybinding_recording
            && keymap::command_by_id(id).is_none()
        {
            self.cancel_keybinding_record(cx);
            return true;
        }
        let platform = ShortcutPlatform::current();
        let Some(chord) = keymap::KeyChord::from_keystroke(keystroke, platform) else {
            self.keybinding_feedback = Some(KeybindingFeedback::Problem(
                keymap::OverrideProblem::Invalid,
            ));
            cx.notify();
            return true;
        };
        self.apply_recorded_chord(chord, cx)
    }

    fn apply_recorded_chord(&mut self, chord: keymap::KeyChord, cx: &mut Context<Self>) -> bool {
        let Some(id) = self.keybinding_recording else {
            return false;
        };
        let Some(spec) = keymap::command_by_id(id) else {
            self.cancel_keybinding_record(cx);
            return true;
        };
        let platform = ShortcutPlatform::current();
        if let Err(problem) = keymap::validate_override(spec, &chord) {
            self.keybinding_feedback = Some(KeybindingFeedback::Problem(problem));
            cx.notify();
            return true;
        }
        let default = keymap::default_chord(spec, platform);
        let is_default = chord.normalized_for(platform) == default.normalized_for(platform);
        let storage = chord.to_storage_string();
        let mut candidate = self.shortcut_sheet_bindings().clone();
        if is_default {
            candidate.remove(spec.id);
        } else {
            candidate.insert(spec.id.to_owned(), storage.clone());
        }
        let conflict = keymap::detect_conflicts(keymap::COMMANDS, &candidate, platform)
            .into_iter()
            .find(|c| c.first == spec.id || c.second == spec.id);
        if let Some(conflict) = conflict {
            let with = if conflict.first == spec.id {
                conflict.second
            } else {
                conflict.first
            };
            self.keybinding_feedback = Some(KeybindingFeedback::Conflict {
                with,
                chord: chord.format_for(platform),
            });
            cx.notify();
            return true;
        }
        self.keybinding_recording = None;
        self.keybinding_feedback = None;
        let saved = self.settings().keybindings.clone();
        let draft = self.shortcut_sheet_draft.get_or_insert(saved);
        if is_default {
            draft.remove(spec.id);
        } else {
            draft.insert(spec.id.to_owned(), storage);
        }
        cx.notify();
        true
    }

    pub(crate) fn reset_keybinding(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.shortcut_sheet_bindings().contains_key(id) {
            return;
        }
        let saved = self.settings().keybindings.clone();
        let draft = self.shortcut_sheet_draft.get_or_insert(saved);
        draft.remove(id);
        if self.keybinding_recording.is_some_and(|active| active == id) {
            self.keybinding_recording = None;
            self.keybinding_feedback = None;
        }
        cx.notify();
    }

    pub(crate) fn reset_all_keybindings(&mut self, cx: &mut Context<Self>) {
        if self.shortcut_sheet_bindings().is_empty() {
            return;
        }
        let saved = self.settings().keybindings.clone();
        let draft = self.shortcut_sheet_draft.get_or_insert(saved);
        draft.clear();
        self.keybinding_recording = None;
        self.keybinding_feedback = None;
        cx.notify();
    }

    pub(crate) fn request_reset_default(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let confirm = self.settings.request_reset_default();
        self.present_confirm(window, cx, confirm);
    }

    pub(crate) fn request_reset_model_dir(
        &mut self,
        id: ModelId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.downloads.is_active(id.as_str()) {
            return;
        }
        if self.settings.is_dirty() {
            self.apply_effects(AppEffects::notice(Notice::save_first()), cx);
            return;
        }
        self.present_confirm(window, cx, SettingsState::request_reset_model_dir(id));
    }

    pub(crate) fn settings_reset_default(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_keybinding_record(cx);
        let effects = self.settings.reset_default();
        self.apply_effects(effects, cx);
    }

    pub(crate) fn set_asr_timing(
        &mut self,
        id: oneasr_core::ModelId,
        timing: oneasr_core::settings::AsrTiming,
        cx: &mut Context<Self>,
    ) {
        let effects = self.settings.set_asr_timing(id, timing);
        self.apply_effects(effects, cx);
    }

    pub(crate) fn set_clean_mode(
        &mut self,
        id: oneasr_core::ModelId,
        on: bool,
        cx: &mut Context<Self>,
    ) {
        let effects = self.settings.set_clean_mode(id, on);
        self.apply_effects(effects, cx);
    }

    pub(crate) fn pick_dir(&mut self, target: DirTarget, cx: &mut Context<Self>) {
        if self.picking {
            return;
        }
        self.picking = true;
        self.apply_effects(AppEffects::command(AppCommand::PickDir(target)), cx);
    }
}

#[cfg(test)]
mod tests {
    use super::{
        DirTarget, SettingsState, UpdateState, apply_dir_pick, restore_saved_settings,
        settings_load_failed,
    };
    use crate::app::NoticeKind;
    use oneasr_core::ModelId;
    use oneasr_core::settings::Settings;
    use std::path::PathBuf;

    #[test]
    fn request_reset_model_dir_is_a_danger_confirm() {
        use crate::app::confirm::ConfirmKind;
        use crate::i18n::{L, t};
        let id = ModelId::Qwen3Asr17B;
        let confirm = SettingsState::request_reset_model_dir(id);
        assert_eq!(confirm.kind, ConfirmKind::ResetModelDir { id });
        assert!(confirm.primary_danger);
        assert_eq!(confirm.title, t(L::MODELS_RESET_DIR_TITLE));
        assert_eq!(confirm.body, t(L::MODELS_RESET_DIR_BODY));
        assert_eq!(confirm.primary, t(L::MODELS_RESET_DIR_OK));
        assert!(confirm.secondary.is_none());
    }

    #[test]
    fn picking_a_model_folder_remembers_it_per_model() {
        let mut s = Settings::default();
        let small = ModelId::Qwen3Asr06B;
        let large = ModelId::Qwen3Asr17B;
        s.select_asr_model(small);
        let small_dir = PathBuf::from("D:/models/asr-0.6b");
        apply_dir_pick(&mut s, DirTarget::Model(small), small_dir.clone());
        assert_eq!(s.dir_for(small), small_dir);

        s.select_asr_model(large);
        let large_dir = PathBuf::from("D:/models/asr-1.7b");
        apply_dir_pick(&mut s, DirTarget::Model(large), large_dir.clone());
        assert_eq!(s.dir_for(small), small_dir, "换尺寸后上一个尺寸的目录丢了");
        assert_eq!(s.dir_for(large), large_dir);

        s.select_asr_model(small);
        assert_eq!(s.asr_model_dir, small_dir);

        let align = ModelId::QwenAlignUltra;
        s.select_aligner_model(align);
        let align_dir = PathBuf::from("D:/models/align");
        apply_dir_pick(&mut s, DirTarget::Model(align), align_dir.clone());
        assert_eq!(s.dir_for(align), align_dir);
    }

    #[test]
    fn picking_a_model_folder_saves_immediately_without_remember_to_save_notice() {
        // 模型页改模型目录走立即落盘分支（与设置抽屉的暂存不同）：
        // 不留脏标记，通知也不许再提「记得保存」。
        let mut state = SettingsState::from_settings(Settings::default());
        let dir = std::env::temp_dir().join("oneasr-test-model-dir");
        let fx = state.apply_dir_pick(DirTarget::Model(ModelId::Qwen3Asr06B), dir.clone());
        let notice = fx.notice.expect("更新模型路径应有通知");
        assert!(
            !notice.text.contains("记得保存") && !notice.text.contains("save to apply"),
            "模型路径已即时保存，通知不该再提保存：{}",
            notice.text
        );
        assert!(!state.dirty, "模型路径应即时保存，不留未保存标记");
        assert_eq!(state.current().dir_for(ModelId::Qwen3Asr06B), dir);
    }

    #[test]
    fn failed_save_rolls_back_the_mutation() {
        // 特征测试（重构前钉住）：改＋存事务保存失败必须回滚到改动前，
        // 并给出错误通知，不许留半截状态在 current 里。
        let root = crate::app::pin_test_data_root();
        let mut state = SettingsState::from_settings(Settings::default());
        // 让必然失败的保存：把 settings.json 换成同名目录，写入必炸。
        let settings_path = root.join("settings.json");
        std::fs::remove_file(&settings_path).ok();
        std::fs::create_dir(&settings_path).ok();
        let id = ModelId::FluidSpeechPro;
        let before = state.current().clean_mode_of(id);
        let fx = state.set_clean_mode(id, !before);
        assert_eq!(
            state.current().clean_mode_of(id),
            before,
            "保存失败必须回滚，current 不许留未落盘的改动"
        );
        let notice = fx.notice.expect("失败应有错误通知");
        assert!(
            matches!(notice.kind, NoticeKind::Error),
            "保存失败的通知必须是 error 级"
        );
        assert!(!state.dirty, "回滚后不该标脏");
    }

    #[test]
    fn settings_load_failures_are_distinct_from_repairs() {
        let mut settings = oneasr_core::SettingsLoadReport::default();
        settings.repairs.push("old -> new".into());
        assert!(!settings_load_failed(&settings));
        settings.parse_error = Some("bad json".into());
        assert!(settings_load_failed(&settings));
    }

    #[test]
    fn settings_discard_restores_the_saved_baseline_more_than_once() {
        let saved = Settings {
            sound: true,
            ui_language: "en".into(),
            ..Default::default()
        };
        let mut current = saved.clone();
        current.sound = false;
        current.ui_language = "zh".into();

        restore_saved_settings(&mut current, &saved);
        assert!(current.sound, "第一次放弃没有恢复提示音");
        assert_eq!(current.ui_language, "en");

        current.sound = false;
        current.ui_language = "zh".into();
        restore_saved_settings(&mut current, &saved);
        assert!(current.sound, "第二次放弃没有恢复提示音");
        assert_eq!(current.ui_language, "en");
    }

    #[test]
    fn settings_state_blocks_default_model_switch_while_dirty() {
        let mut st = SettingsState::from_settings(Settings::default());
        st.mutate(|s| s.sound = !s.sound);
        assert!(st.is_dirty());

        let fx = st.set_default_model(ModelId::Qwen3Asr17B);
        assert_eq!(fx.notice.as_ref().map(|n| n.kind), Some(NoticeKind::Warn));
        assert_eq!(
            st.current().selected_asr_id(),
            Settings::default().selected_asr_id(),
            "设置脏态下切换默认模型不该改内存选择"
        );
    }

    #[test]
    fn settings_state_reset_preserves_ui_language_and_marks_dirty() {
        let initial = Settings {
            ui_language: "en".into(),
            asr_batch: 8,
            ..Default::default()
        };
        let mut st = SettingsState::from_settings(initial);

        let fx = st.reset_default();
        assert!(st.is_dirty());
        assert_eq!(st.current().ui_language, "en");
        assert_eq!(st.current().asr_batch, Settings::default().asr_batch);
        assert_eq!(fx.notice.as_ref().map(|n| n.kind), Some(NoticeKind::Info));

        let fx_discard = st.discard();
        assert!(!st.is_dirty());
        assert!(fx_discard.sync_ui_lang);
        assert_eq!(fx_discard.sync_theme.as_deref(), Some("celadon"));
        assert_eq!(st.current().asr_batch, 8);
    }

    #[test]
    fn update_state_transitions_only_once_while_checking() {
        let mut st = SettingsState::from_settings(Settings::default());
        let fx = st.begin_check_update();
        assert_eq!(*st.update_state(), UpdateState::Checking);
        assert_eq!(fx.commands.len(), 1);

        let dup = st.begin_check_update();
        assert!(dup.commands.is_empty(), "检查进行中不能重复发请求");

        st.apply_update_result(Ok(oneasr_core::update::UpdateStatus::Newer {
            tag: "v9.9.9".into(),
            url: "https://example.com".into(),
        }));
        assert!(matches!(
            st.update_state(),
            UpdateState::Available { tag, .. } if tag == "v9.9.9"
        ));
    }

    #[test]
    fn switching_to_fluid_and_toggling_native_timestamps_reconciles_language() {
        for (ui, expected_model, expected_timing) in [
            (
                "zh",
                "默认模型已切到 Fluid Speech Pro，默认语言已同步为 自动检测",
                "当前模型组合不支持原默认语言，已同步为 English",
            ),
            (
                "en",
                "Default model switched to Fluid Speech Pro; default language adjusted to Auto-detect",
                "Default language adjusted to English for the active models",
            ),
        ] {
            let mut st = SettingsState::from_settings(Settings {
                ui_language: ui.into(),
                language: "zh".into(),
                ..Settings::default()
            });
            let fx = st.set_default_model(ModelId::FluidSpeechPro);
            assert_eq!(st.current().selected_asr_id(), ModelId::FluidSpeechPro);
            assert_eq!(
                st.current().language,
                oneasr_core::lang::LANG_AUTO,
                "切到支持自动检测的 Fluid 时，不受支持的 zh 必须自动回落到 auto"
            );
            assert_eq!(
                fx.notice.as_ref().map(|n| n.text.as_str()),
                Some(expected_model)
            );

            st.current.language = "nl".into();
            st.current.aligner_model = oneasr_core::model::QWEN_ALIGN_ULTRA.into();
            let fx2 = st.set_asr_timing(
                ModelId::FluidSpeechPro,
                oneasr_core::settings::AsrTiming::Aligner(ModelId::QwenAlignUltra),
            );
            assert!(!st.current().uses_native_timestamps());
            assert_eq!(
                st.current().language,
                "en",
                "关闭自带时间轴并配 Qwen 时间轴模型时，不受支持的 nl 必须回落到 en"
            );
            assert_eq!(
                fx2.notice.as_ref().map(|n| n.kind),
                Some(NoticeKind::Info),
                "关闭自带时间轴触发语言同步时必须给出 Info 提示"
            );
            assert_eq!(
                fx2.notice.as_ref().map(|n| n.text.as_str()),
                Some(expected_timing)
            );
        }
    }

    #[test]
    fn mutating_a_setting_back_to_the_saved_value_clears_dirty() {
        let mut st = SettingsState::from_settings(Settings::default());
        let saved_sound = st.current().sound;
        st.mutate(|s| s.sound = !saved_sound);
        assert!(st.is_dirty(), "改到与快照不同的值必须标脏");
        st.mutate(|s| s.sound = saved_sound);
        assert!(
            !st.is_dirty(),
            "改回与已保存快照一致的值后，dirty 必须自动清掉"
        );
    }

    #[test]
    fn dir_target_slugs_are_stable_and_language_independent() {
        assert_eq!(DirTarget::Output.slug(), "output");
        assert_eq!(
            DirTarget::Model(ModelId::Qwen3Asr06B).slug(),
            format!("model-{}", ModelId::Qwen3Asr06B.as_str())
        );
    }
}

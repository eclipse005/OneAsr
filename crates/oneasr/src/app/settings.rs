use std::path::PathBuf;

use gpui_kit::*;
use oneasr_core::ModelId;
use oneasr_core::settings::Settings;

use crate::app::confirm::{Confirm, ConfirmKind};
use crate::app::effects::{AppCommand, AppEffects};
use crate::app::hotwords::HotwordState;
use crate::app::{Notice, OneAsrApp};
use crate::i18n::L;
use crate::ui::setup::SetupState;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum UpdateState {
    Idle,
    Checking,
    UpToDate,
    Available { tag: String, url: String },
    Failed(oneasr_core::update::UpdateError),
}

// Asr / Aligner 变体由设置页/单测使用，生产路径优先用 DirTarget::Model。
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirTarget {
    Asr,
    Aligner,
    Output,
    /// 模型屏的「选择目录…」：指定给具体某个模型，不要求它是当前默认。
    Model(ModelId),
}

impl DirTarget {
    pub fn label(self) -> &'static str {
        match self {
            DirTarget::Asr => crate::i18n::t(L::S_ASR_DIR),
            DirTarget::Aligner => crate::i18n::t(L::S_ALIGN_DIR),
            DirTarget::Model(id) => id.label(oneasr_core::i18n::ui_lang()),
            DirTarget::Output => crate::i18n::t(L::S_OUTPUT_DIR),
        }
    }
}

pub(super) fn apply_dir_pick(settings: &mut Settings, target: DirTarget, path: PathBuf) {
    match target {
        DirTarget::Asr => {
            settings.set_asr_dir(path);
        }
        DirTarget::Aligner => {
            settings.set_aligner_dir(path);
        }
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

    #[cfg(test)]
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
        self.dirty = true;
    }

    pub(crate) fn save_raw(&mut self) -> Result<(), String> {
        self.current.save()?;
        oneasr_core::i18n::set_ui_lang(self.current.resolved_ui_language());
        self.snapshot = self.current.clone();
        self.dirty = false;
        Ok(())
    }

    pub(crate) fn save_with_hotwords(&mut self, hotwords: &mut HotwordState) -> AppEffects {
        let hotwords_dirty = hotwords.is_dirty();
        let settings_result = self.current.save();
        let hotwords_result = if hotwords_dirty {
            Some(hotwords.save_raw())
        } else {
            None
        };
        let settings_ok = settings_result.is_ok();
        let mut effects = AppEffects::notify();
        if settings_ok {
            self.snapshot = self.current.clone();
            self.dirty = false;
            effects.sync_ui_lang = true;
            effects.sync_theme = Some(self.current.selected_theme.clone());
            effects.sync_worker = true;
        }
        let notice = match (settings_result, hotwords_result) {
            (Ok(_), Some(Err(err))) => {
                Notice::error(crate::i18n::half_commit_hotwords_failed(&err))
            }
            (Err(err), Some(Ok(_))) => {
                Notice::error(crate::i18n::half_commit_settings_failed(&err))
            }
            (Err(err), _) => Notice::error(err),
            (Ok(_), _) => {
                effects.beep = Some(crate::sfx::Sfx::Click);
                Notice::ok(crate::i18n::t(L::SETTINGS_SAVED_OK))
            }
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

    pub(crate) fn apply_dir_pick(&mut self, target: DirTarget, path: PathBuf) -> AppEffects {
        let per_model = matches!(target, DirTarget::Model(_));
        if per_model {
            if self.dirty {
                return AppEffects::notice(Notice::warn(crate::i18n::t(L::MODELS_SAVE_FIRST)));
            }
            let backup = self.current.clone();
            apply_dir_pick(&mut self.current, target, path);
            let mut effects = AppEffects::notify();
            match self.current.save() {
                Ok(_) => {
                    self.snapshot = self.current.clone();
                    effects.sync_worker = true;
                    effects.notice = Some(Notice::ok(crate::i18n::t(L::PATH_UPDATED)));
                }
                Err(err) => {
                    // 立即落盘失败必须回滚内存态，防止 current 与磁盘分叉且 dirty==false
                    // （TLA+ `DownloadSettingsSetup::InvFailedSaveNeverDiverges`）。
                    self.current = backup;
                    effects.notice = Some(Notice::error(err));
                }
            }
            effects
        } else {
            apply_dir_pick(&mut self.current, target, path);
            self.dirty = true;
            AppEffects::notice(Notice::info(crate::i18n::t(L::PATH_UPDATED)))
        }
    }

    pub(crate) fn reset_model_dir(&mut self, id: ModelId) -> AppEffects {
        if self.dirty {
            return AppEffects::notice(Notice::warn(crate::i18n::t(L::MODELS_SAVE_FIRST)));
        }
        let backup = self.current.clone();
        self.current.reset_model_dir(id);
        let mut effects = AppEffects::notify();
        match self.current.save() {
            Ok(_) => {
                self.snapshot = self.current.clone();
                effects.sync_worker = true;
                effects.notice = Some(Notice::ok(crate::i18n::t(L::MODELS_DIR_RESET)));
            }
            Err(err) => {
                self.current = backup;
                effects.notice = Some(Notice::error(err));
            }
        }
        effects
    }

    pub(crate) fn set_default_model(&mut self, id: ModelId) -> AppEffects {
        if id.kind() == oneasr_core::ModelKind::Hotword {
            return AppEffects::default();
        }
        if self.dirty {
            return AppEffects::notice(Notice::warn(crate::i18n::t(L::MODELS_SAVE_FIRST)));
        }
        let backup = self.current.clone();
        match id.kind() {
            oneasr_core::ModelKind::Asr => self.current.select_asr_model(id),
            oneasr_core::ModelKind::Align => self.current.select_aligner_model(id),
            oneasr_core::ModelKind::Hotword => return AppEffects::default(),
        }
        // 新模型组合不再认得旧默认语言时同步回落到第一个受支持的语种，避免新任务一建就被门禁拦。
        let adjusted = self.current.reconcile_language_for_models();
        let mut effects = AppEffects::notify();
        match self.current.save() {
            Ok(_) => {
                self.snapshot = self.current.clone();
                effects.sync_worker = true;
                effects.beep = Some(crate::sfx::Sfx::Click);
                let ui = oneasr_core::i18n::ui_lang();
                let label = id.label(ui);
                let msg = match adjusted {
                    Some(lang_id) => crate::i18n::models_default_set_with_lang(
                        label,
                        &crate::i18n::source_language_label(&lang_id, ui),
                    ),
                    None => crate::i18n::models_default_set(label),
                };
                effects.notice = Some(Notice::ok(msg));
            }
            Err(err) => {
                self.current = backup;
                effects.notice = Some(Notice::error(err));
            }
        }
        effects
    }

    pub(crate) fn set_fluid_native_timestamps(&mut self, on: bool) -> AppEffects {
        if self.dirty {
            return AppEffects::notice(Notice::warn(crate::i18n::t(L::MODELS_SAVE_FIRST)));
        }
        if self.current.fluid_native_timestamps == on {
            return AppEffects::default();
        }
        let backup = self.current.clone();
        self.current.fluid_native_timestamps = on;
        let adjusted = self.current.reconcile_language_for_models();
        let mut effects = AppEffects::notify();
        match self.current.save() {
            Ok(_) => {
                self.snapshot = self.current.clone();
                effects.sync_worker = true;
                effects.beep = Some(crate::sfx::Sfx::Click);
                if let Some(lang_id) = adjusted {
                    let ui = oneasr_core::i18n::ui_lang();
                    effects.notice = Some(Notice::info(crate::i18n::models_lang_adjusted(
                        &crate::i18n::source_language_label(&lang_id, ui),
                    )));
                }
            }
            Err(err) => {
                self.current = backup;
                effects.notice = Some(Notice::error(err));
            }
        }
        effects
    }

    pub(crate) fn set_fluid_clean_mode(&mut self, on: bool) -> AppEffects {
        if self.dirty {
            return AppEffects::notice(Notice::warn(crate::i18n::t(L::MODELS_SAVE_FIRST)));
        }
        if self.current.fluid_clean_mode == on {
            return AppEffects::default();
        }
        let backup = self.current.clone();
        self.current.fluid_clean_mode = on;
        let mut effects = AppEffects::notify();
        match self.current.save() {
            Ok(_) => {
                self.snapshot = self.current.clone();
                effects.sync_worker = true;
                effects.beep = Some(crate::sfx::Sfx::Click);
            }
            Err(err) => {
                self.current = backup;
                effects.notice = Some(Notice::error(err));
            }
        }
        effects
    }

    pub(crate) fn apply_setup_draft(&mut self, draft: &SetupState) -> Result<AppEffects, Notice> {
        let apply = |s: &mut Settings| {
            s.language = oneasr_core::lang::normalize_source_language(&draft.language);
            s.output_srt = draft.output_srt;
            s.output_txt = draft.output_txt;
            s.output_vtt = draft.output_vtt;
            s.output_ass = draft.output_ass;
            s.output_json = draft.output_json;
            s.fluid_native_timestamps = draft.fluid_native_timestamps;
            s.fluid_clean_mode = draft.fluid_clean_mode;
            s.select_asr_model(draft.effective_asr());
            s.select_aligner_model(draft.aligner);
            s.reconcile_language_for_models();
        };
        // 如果设置页有无关的未保存草稿，只把向导字段叠到 snapshot 上写盘，
        // 绝不借向导悄悄把设置页未保存改动提交掉（TLA+ `InvSetupNeverCommitsUnrelatedDirty`）。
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

    /// 复制任务日志路径。设置页同时有「打开」和「在文件夹里显示」，但用户常常
    /// 是要把路径贴进别处（issue、聊天），所以给它一个自己的入口。
    pub(crate) fn copy_task_log_path(&mut self, cx: &mut Context<Self>) {
        let path = crate::crashlog::log_path().display().to_string();
        let effects = AppEffects::notice(Notice::ok(crate::i18n::t(L::PATH_COPIED)))
            .with_command(AppCommand::CopyClipboard(path));
        self.apply_effects(effects, cx);
    }

    /// 在文件管理器里定位配置文件：路径可复制，也要能直接看到它在哪。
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

    /// 切换界面语言：草稿与全局 `ui_lang` 一次对齐。
    ///
    /// 设置页的分段控件以前自己改草稿、自己调 `set_ui_lang`，于是任何新增的
    /// 语言入口都得再把这两步抄一遍；漏掉后一步时界面立刻自相矛盾（下半截
    /// 还是旧语言）。现在只有这一个入口。
    pub(crate) fn set_ui_language(&mut self, value: &str, cx: &mut Context<Self>) {
        self.update_settings(cx, |s| s.ui_language = value.to_owned());
        oneasr_core::i18n::set_ui_lang(self.settings.current().resolved_ui_language());
        cx.notify();
    }

    pub(crate) fn settings_save(&mut self, cx: &mut Context<Self>) {
        let effects = self.settings.save_with_hotwords(&mut self.hotwords);
        self.apply_effects(effects, cx);
    }

    pub(crate) fn settings_discard(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let effects = self.settings.discard();
        self.apply_effects(effects, cx);
    }

    pub(crate) fn request_reset_default(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let confirm = self.settings.request_reset_default();
        self.present_confirm(window, cx, confirm);
    }

    pub(crate) fn settings_reset_default(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let effects = self.settings.reset_default();
        self.apply_effects(effects, cx);
    }

    pub(crate) fn set_fluid_native_timestamps(&mut self, on: bool, cx: &mut Context<Self>) {
        let effects = self.settings.set_fluid_native_timestamps(on);
        self.apply_effects(effects, cx);
    }

    pub(crate) fn set_fluid_clean_mode(&mut self, on: bool, cx: &mut Context<Self>) {
        let effects = self.settings.set_fluid_clean_mode(on);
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
    fn picking_a_model_folder_remembers_it_per_model() {
        let mut s = Settings::default();
        let small = ModelId::Qwen3Asr06B;
        let large = ModelId::Qwen3Asr17B;
        s.select_asr_model(small);
        let small_dir = PathBuf::from("D:/models/asr-0.6b");
        apply_dir_pick(&mut s, DirTarget::Asr, small_dir.clone());
        assert_eq!(s.asr_dir_for(small), small_dir);

        s.select_asr_model(large);
        let large_dir = PathBuf::from("D:/models/asr-1.7b");
        apply_dir_pick(&mut s, DirTarget::Asr, large_dir.clone());
        assert_eq!(
            s.asr_dir_for(small),
            small_dir,
            "换尺寸后上一个尺寸的目录丢了"
        );
        assert_eq!(s.asr_dir_for(large), large_dir);

        s.select_asr_model(small);
        assert_eq!(s.asr_model_dir, small_dir);

        let align = ModelId::QwenAlignUltra;
        s.select_aligner_model(align);
        let align_dir = PathBuf::from("D:/models/align");
        apply_dir_pick(&mut s, DirTarget::Aligner, align_dir.clone());
        assert_eq!(s.aligner_dir_for(align), align_dir);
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
        let mut st = SettingsState::from_settings(Settings {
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
        let auto_label = crate::i18n::source_language_label(
            oneasr_core::lang::LANG_AUTO,
            oneasr_core::i18n::ui_lang(),
        );
        let msg = fx.notice.as_ref().map(|n| n.text.as_str()).unwrap_or("");
        assert!(
            msg.contains(&auto_label),
            "语言被自动同步时必须在提示条明确告诉用户（含 {auto_label}），不能静默改掉：{msg}"
        );

        st.current.language = "nl".into();
        st.current.aligner_model = oneasr_core::model::QWEN_ALIGN_ULTRA.into();
        let fx2 = st.set_fluid_native_timestamps(false);
        assert!(!st.current().fluid_native_timestamps);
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
        assert!(
            fx2.notice
                .as_ref()
                .is_some_and(|n| n.text.contains("English")),
            "提示文案必须点名同步后的新语言：{:?}",
            fx2.notice
        );
    }
}

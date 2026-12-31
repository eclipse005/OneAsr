use std::collections::BTreeMap;
use std::path::PathBuf;

use gpui_kit::*;
use oneasr_core::settings::Settings;
use oneasr_core::{ModelId, ModelKind};

use crate::app::effects::{AppCommand, AppEffects};
use crate::app::settings::DirTarget;

/// 这次转写要不要带时间轴的产物：直接委托给 `PipelinePlan`（单一出处）。
pub(crate) fn settings_want_timed_output(s: &Settings) -> bool {
    oneasr_core::PipelinePlan::for_transcribe(s, &Default::default()).wants_timed_output()
}
use crate::app::{Notice, OneAsrApp};
use crate::i18n::L;

pub struct EngineStatus {
    pub label: String,
    pub ready: bool,
    pub skipped: Option<String>,
    pub reason: Option<String>,
}

#[derive(Default)]
pub(crate) struct DownloadState {
    active: BTreeMap<String, u32>,
    cancel: BTreeMap<String, oneasr_core::DownloadHandle>,
    preview_variant: BTreeMap<String, bool>,
}

impl DownloadState {
    pub(crate) fn is_active(&self, key: &str) -> bool {
        self.active.contains_key(key)
    }

    #[cfg(test)]
    pub(crate) fn mark_active_for_test(&mut self, id: ModelId, percent: u32) {
        self.active.insert(id.as_str().to_owned(), percent);
    }

    pub(crate) fn cancel_all(&mut self) {
        for (_, handle) in std::mem::take(&mut self.cancel) {
            handle.cancel();
        }
    }

    pub(crate) fn percent(&self, key: &str) -> Option<u32> {
        self.active.get(key).copied()
    }

    pub(crate) fn preview_variant(&self, base: ModelId) -> Option<bool> {
        self.preview_variant.get(base.as_str()).copied()
    }

    pub(crate) fn set_preview_variant(&mut self, base: ModelId, variant: bool) {
        self.preview_variant
            .insert(base.as_str().to_owned(), variant);
    }

    pub(crate) fn start(&mut self, model_id: ModelId, dir: PathBuf) -> AppEffects {
        let key = model_id.as_str().to_owned();
        if self.active.contains_key(&key) {
            return AppEffects::default();
        }
        let label = model_id.label(oneasr_core::i18n::ui_lang()).to_owned();
        let handle = oneasr_core::DownloadHandle::new(model_id, dir);
        self.cancel.insert(key.clone(), handle.clone());
        self.active.insert(key, 0);
        AppEffects::notice(Notice::live(
            "download",
            crate::i18n::model_download_start(&label),
        ))
        .with_beep(crate::sfx::Sfx::Click)
        .with_command(AppCommand::StartDownload {
            model_id,
            label,
            handle,
        })
    }

    pub(crate) fn cancel_id(&mut self, id: ModelId) -> AppEffects {
        if let Some(handle) = self.cancel.remove(id.as_str()) {
            handle.cancel();
        }
        AppEffects::notify()
    }

    pub(crate) fn cancel_by_key(&mut self, key: &str) -> AppEffects {
        if let Some(handle) = self.cancel.get(key).cloned() {
            handle.cancel();
        }
        AppEffects::notify()
    }

    pub(crate) fn on_progress(&mut self, key: &str, percent: u32, message: String) -> AppEffects {
        let Some(pct) = self.active.get_mut(key) else {
            return AppEffects::default();
        };
        if *pct == percent {
            // 同一整数百分比已通知过：core 按 0.35s 节流后长文件里同 percent
            // 仍会连发，再发 notice 只会白触发一次全窗重渲染。
            return AppEffects::default();
        }
        *pct = percent;
        AppEffects::notice(Notice::live("download", message))
    }

    pub(crate) fn on_done(
        &mut self,
        key: &str,
        ok: bool,
        cancelled: bool,
        message: String,
    ) -> AppEffects {
        self.active.remove(key);
        self.cancel.remove(key);
        let notice = if ok {
            Notice::ok(message)
        } else if cancelled {
            Notice::info(message)
        } else {
            Notice::error(message)
        };
        AppEffects::notice(notice)
    }
}

pub(crate) fn model_ready_in(settings: &Settings, id: ModelId) -> bool {
    let dir = settings.model_dir(id);
    if id.has_role(ModelKind::Hotword) {
        return oneasr_core::check_hotword_model_dir(&dir).is_ok();
    }
    oneasr_core::check_model_dir(id, &dir).is_ok()
}

impl OneAsrApp {
    pub(crate) fn download_percent(&self, key: &str) -> Option<u32> {
        self.downloads.percent(key)
    }

    pub(crate) fn is_downloading(&self, key: &str) -> bool {
        self.downloads.is_active(key)
    }

    pub(crate) fn model_card_variant(&self, base: ModelId) -> ModelId {
        if !base.has_variant() {
            return base;
        }
        if let Some(variant) = self.downloads.preview_variant(base) {
            return base.with_variant(variant);
        }
        let active = self.settings.current().selected_asr_id();
        if active.asr_base() == base {
            active
        } else {
            base
        }
    }

    pub(crate) fn set_model_card_variant(
        &mut self,
        base: ModelId,
        variant: bool,
        cx: &mut Context<Self>,
    ) {
        if !base.has_variant() {
            return;
        }
        let target = base.with_variant(variant);
        if self.settings.current().selected_asr_id().asr_base() == base
            && self.settings.current().selected_asr_id() != target
        {
            if self.settings.is_dirty() {
                self.apply_effects(AppEffects::notice(Notice::save_first()), cx);
                return;
            }
            // 预览规格等 set_default_model 保存成功后再同步：落盘失败时
            // settings 会回滚，预览先改就会和真实选中规格脱节。
            self.set_default_model(target, cx);
            return;
        }
        self.downloads.set_preview_variant(base, variant);
        cx.notify();
    }

    pub fn engine_status(&self) -> (EngineStatus, EngineStatus) {
        let s = self.settings.current();
        let asr_id = s.selected_asr_id();
        let align_id = s.timeline_aligner();
        let asr_err = oneasr_core::check_model_dir(asr_id, &s.asr_model_dir).err();
        let wants_timed = settings_want_timed_output(s);
        let needs_aligner = s.needs_external_aligner(None);

        let align = if wants_timed && s.uses_native_timestamps() {
            EngineStatus {
                label: crate::i18n::short_label(asr_id),
                ready: asr_err.is_none(),
                skipped: None,
                reason: asr_err.as_ref().map(|e| e.to_string()),
            }
        } else if needs_aligner {
            let align_err = oneasr_core::check_model_dir(align_id, &s.aligner_model_dir).err();
            EngineStatus {
                label: crate::i18n::short_label(align_id),
                ready: align_err.is_none(),
                skipped: None,
                reason: align_err.map(|e| e.to_string()),
            }
        } else {
            EngineStatus {
                label: crate::i18n::short_label(align_id),
                ready: false,
                skipped: Some(crate::i18n::t(L::ENGINE_SKIPPED).to_owned()),
                reason: None,
            }
        };
        (
            EngineStatus {
                label: crate::i18n::short_label(asr_id),
                ready: asr_err.is_none(),
                skipped: None,
                reason: asr_err.map(|e| e.to_string()),
            },
            align,
        )
    }

    pub fn sensevoice_status(&self) -> EngineStatus {
        let err = oneasr_core::check_hotword_model_dir(
            &self.settings.current().resolved_sensevoice_model_dir(),
        )
        .err();
        EngineStatus {
            label: ModelId::SenseVoiceSmall.short_label().to_owned(),
            ready: err.is_none(),
            skipped: None,
            reason: err.map(|e| e.to_string()),
        }
    }

    pub(crate) fn model_ready(&self, id: ModelId) -> bool {
        model_ready_in(self.settings.current(), id)
    }

    pub(crate) fn model_home_dir(&self, id: ModelId) -> PathBuf {
        self.settings.current().model_dir(id)
    }

    pub(crate) fn pick_model_dir(&mut self, id: ModelId, cx: &mut Context<Self>) {
        if self.downloads.is_active(id.as_str()) {
            return;
        }
        if self.settings.is_dirty() {
            self.apply_effects(AppEffects::notice(Notice::save_first()), cx);
            return;
        }
        self.pick_dir(DirTarget::Model(id), cx);
    }

    pub(crate) fn reset_model_dir(&mut self, id: ModelId, cx: &mut Context<Self>) {
        if self.downloads.is_active(id.as_str()) {
            return;
        }
        let effects = self.settings.reset_model_dir(id);
        self.apply_effects(effects, cx);
    }

    pub(crate) fn open_models(&mut self, cx: &mut Context<Self>) {
        self.screen = crate::ui::Screen::Models;
        cx.notify();
    }

    pub(crate) fn download_model_id(&mut self, id: ModelId, cx: &mut Context<Self>) {
        if let Some(setup) = self.setup.as_mut() {
            setup.errors.remove(id.as_str());
        }
        let dir = self.model_home_dir(id);
        let effects = self.downloads.start(id, dir);
        self.apply_effects(effects, cx);
    }

    pub(crate) fn set_default_model(&mut self, id: ModelId, cx: &mut Context<Self>) {
        super::note_activation();
        let effects = self.settings.set_default_model(id);
        if id.has_role(ModelKind::Asr)
            && self.settings.current().selected_asr_id() == id
            && id.asr_base().has_variant()
        {
            self.downloads
                .set_preview_variant(id.asr_base(), id.is_variant());
        }
        self.apply_effects(effects, cx);
    }

    pub(crate) fn open_model_dir(&mut self, id: ModelId, cx: &mut Context<Self>) {
        let dir = self.model_home_dir(id);
        self.apply_effects(AppEffects::command(AppCommand::OpenDir(dir)), cx);
    }

    pub(crate) fn open_models_root(&mut self, cx: &mut Context<Self>) {
        let dir = oneasr_core::model::resolve_models_root();
        self.apply_effects(AppEffects::command(AppCommand::OpenDir(dir)), cx);
    }

    pub(crate) fn cancel_download_id(&mut self, id: ModelId, cx: &mut Context<Self>) {
        let effects = self.downloads.cancel_id(id);
        self.apply_effects(effects, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::DownloadState;
    use crate::app::NoticeKind;
    use crate::app::effects::AppCommand;
    use oneasr_core::ModelId;
    use std::path::PathBuf;

    #[test]
    fn download_state_tracks_progress_completion_and_dedupes_starts() {
        let mut dl = DownloadState::default();
        let id = ModelId::Qwen3Asr06B;
        let key = id.as_str();

        let fx1 = dl.start(id, PathBuf::from("models"));
        assert!(dl.is_active(key));
        assert_eq!(dl.percent(key), Some(0));
        assert!(matches!(
            fx1.commands.as_slice(),
            [AppCommand::StartDownload { .. }]
        ));

        let fx_dup = dl.start(id, PathBuf::from("models"));
        assert!(fx_dup.commands.is_empty(), "同模型下载中不能重复发起");

        let fx42 = dl.on_progress(key, 42, "42%".into());
        assert_eq!(dl.percent(key), Some(42));
        assert!(fx42.notice.is_some() && fx42.notify, "percent 变化要通知");

        let fx_same = dl.on_progress(key, 42, "42%".into());
        assert!(
            fx_same.notice.is_none() && !fx_same.notify,
            "同 percent 重复回调不能再触发全窗重渲染"
        );

        let fx43 = dl.on_progress(key, 43, "43%".into());
        assert!(fx43.notice.is_some(), "percent 再变要恢复通知");

        let fx_done = dl.on_done(key, false, true, "cancelled".into());
        assert!(!dl.is_active(key));
        assert_eq!(
            fx_done.notice.as_ref().map(|n| n.kind),
            Some(NoticeKind::Info),
            "主动取消不能标成 Error"
        );
    }

    #[test]
    fn timed_output_helper_counts_json_but_not_txt() {
        use super::settings_want_timed_output;
        use oneasr_core::settings::Settings;
        let mut s = Settings {
            output_srt: false,
            output_vtt: false,
            output_ass: false,
            output_json: false,
            output_txt: true,
            ..Settings::default()
        };
        assert!(!settings_want_timed_output(&s), "纯 TXT 不需要时间轴");
        s.output_json = true;
        assert!(
            settings_want_timed_output(&s),
            "JSON 带时间轴，必须计入时间轴产物（与 PipelinePlan 同源）"
        );
        s.output_json = false;
        s.output_vtt = true;
        assert!(settings_want_timed_output(&s), "VTT 需要时间轴");
        s.output_vtt = false;
        s.output_lrc = true;
        assert!(settings_want_timed_output(&s), "LRC 需要时间轴");
    }
}

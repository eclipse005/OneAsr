use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Instant;

use gpui_kit::*;
use oneasr_core::settings::Settings;
use oneasr_core::{ModelId, ModelKind};

use crate::app::effects::{AppCommand, AppEffects};
use crate::app::settings::DirTarget;
use crate::app::{Notice, OneAsrApp};
use crate::i18n::L;

/// 一行的浮起状态。`epoch` 一变，渲染侧的动画元素就重挂，动画从头播。
#[derive(Debug, Clone, Copy)]
pub(crate) struct ModelRowLift {
    /// 视觉上该不该浮着。
    pub(crate) lifted: bool,
    pub(crate) epoch: u32,
    /// 本次悬停的开始时刻。
    pub(crate) since: Instant,
    /// 这次切换的起始进度：离开时快照当时的上升进度，落下从它接续。
    pub(crate) from: f32,
}

impl Default for ModelRowLift {
    fn default() -> Self {
        Self {
            lifted: false,
            epoch: 0,
            since: Instant::now(),
            from: 0.0,
        }
    }
}

pub struct EngineStatus {
    pub label: String,
    pub ready: bool,
    pub skipped: Option<String>,
    pub reason: Option<String>,
}

// Asr / Aligner 变体生产路径已由 download_model_id(ModelId) 取代，单测仍覆盖其 key 规则。
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadTarget {
    Asr,
    Aligner,
    SenseVoice,
}

#[derive(Default)]
pub(crate) struct DownloadState {
    active: BTreeMap<String, u32>,
    cancel: BTreeMap<String, oneasr_core::DownloadHandle>,
    row_hover: BTreeMap<String, ModelRowLift>,
}

impl DownloadState {
    pub(crate) fn is_active(&self, key: &str) -> bool {
        self.active.contains_key(key)
    }

    pub(crate) fn percent(&self, key: &str) -> Option<u32> {
        self.active.get(key).copied()
    }

    pub(crate) fn hover_lift(&self, id: ModelId) -> ModelRowLift {
        self.row_hover.get(id.as_str()).copied().unwrap_or_default()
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
        AppEffects::notice(Notice::info(crate::i18n::model_download_start(&label)))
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
        // 取消走 DownloadDone(cancelled)，那里统一清 active / errors。
        AppEffects::notify()
    }

    pub(crate) fn on_progress(&mut self, key: &str, percent: u32, message: String) -> AppEffects {
        if let Some(pct) = self.active.get_mut(key) {
            *pct = percent;
        }
        AppEffects::notice(Notice::info(message))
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

    pub(crate) fn set_hover(&mut self, id: ModelId, hovered: bool, now: Instant) -> bool {
        let key = id.as_str().to_string();
        let entry = self.row_hover.entry(key).or_insert(ModelRowLift {
            lifted: false,
            epoch: 0,
            since: now,
            from: 0.0,
        });
        if hovered {
            // 重复的 enter 事件不要重播动画，否则鼠标每动一下都会从头升。
            if entry.lifted {
                return false;
            }
            entry.lifted = true;
            entry.from = 0.0;
            entry.epoch = entry.epoch.wrapping_add(1);
            entry.since = now;
            return true;
        }

        // 离开立刻落回，但从**当前进度**接续：不会先跳到顶点再降。
        if !entry.lifted {
            return false;
        }
        entry.lifted = false;
        entry.from =
            crate::design::motion::lift_progress(now.saturating_duration_since(entry.since));
        entry.epoch = entry.epoch.wrapping_add(1);
        true
    }
}

pub(crate) fn model_ready_in(settings: &Settings, id: ModelId) -> bool {
    let dir = settings.model_dir(id);
    match id.kind() {
        ModelKind::Asr => oneasr_core::asr::check_asr_model_dir(&dir).is_ok(),
        ModelKind::Align => oneasr_core::asr::check_aligner_model_dir(&dir).is_ok(),
        ModelKind::Hotword => oneasr_core::asr::check_sensevoice_model_dir(&dir).is_ok(),
    }
}

fn model_download_key(settings: &Settings, which: DownloadTarget) -> String {
    model_download_id(settings, which).as_str().to_owned()
}

fn model_download_id(settings: &Settings, which: DownloadTarget) -> ModelId {
    match which {
        DownloadTarget::Asr => settings.selected_asr_id(),
        DownloadTarget::Aligner => settings.selected_aligner_id(),
        DownloadTarget::SenseVoice => ModelId::SenseVoiceSmall,
    }
}

impl OneAsrApp {
    pub(crate) fn download_percent(&self, key: &str) -> Option<u32> {
        self.downloads.percent(key)
    }

    pub(crate) fn is_downloading(&self, key: &str) -> bool {
        self.downloads.is_active(key)
    }

    pub(crate) fn model_row_lift(&self, id: ModelId) -> ModelRowLift {
        self.downloads.hover_lift(id)
    }

    pub fn engine_status(&self) -> (EngineStatus, EngineStatus) {
        let s = self.settings.current();
        let asr_err = oneasr_core::asr::check_asr_model_dir(&s.asr_model_dir).err();
        let timed_output = s.output_srt || s.output_ass;
        let align_err = if timed_output {
            oneasr_core::asr::check_aligner_model_dir(&s.aligner_model_dir).err()
        } else {
            None
        };
        (
            EngineStatus {
                label: s.asr_model.replace("-hf", ""),
                ready: asr_err.is_none(),
                skipped: None,
                reason: asr_err.map(|e| e.to_string()),
            },
            EngineStatus {
                label: s.aligner_model.replace("-hf", ""),
                ready: timed_output && align_err.is_none(),
                skipped: (!timed_output).then(|| crate::i18n::t(L::NOT_NEEDED_TXT).to_owned()),
                reason: align_err.map(|e| e.to_string()),
            },
        )
    }

    pub fn sensevoice_status(&self) -> EngineStatus {
        let err = oneasr_core::asr::check_sensevoice_model_dir(
            &self.settings.current().resolved_sensevoice_model_dir(),
        )
        .err();
        EngineStatus {
            label: ModelId::SenseVoiceSmall.as_str().to_owned(),
            ready: err.is_none(),
            skipped: None,
            reason: err.map(|e| e.to_string()),
        }
    }

    /// 按模型 id 查真实就绪态（不依赖当前选中的角色）。
    pub(crate) fn model_ready(&self, id: ModelId) -> bool {
        model_ready_in(self.settings.current(), id)
    }

    pub(crate) fn open_model_folder(&mut self, target: DirTarget, cx: &mut Context<Self>) {
        let s = self.settings.current();
        let dir = match target {
            DirTarget::Asr => s.asr_model_dir.clone(),
            DirTarget::Aligner => s.aligner_model_dir.clone(),
            DirTarget::Output => s.resolved_output_dir(),
            DirTarget::Model(id) => s.model_dir(id),
        };
        self.apply_effects(AppEffects::command(AppCommand::OpenDir(dir)), cx);
    }

    pub(crate) fn download_key(&self, which: DownloadTarget) -> String {
        model_download_key(self.settings.current(), which)
    }

    /// 这个模型当前该用哪个目录：自定义过就用自定义的，否则是安装目录下的同名子目录。
    pub(crate) fn model_home_dir(&self, id: ModelId) -> PathBuf {
        self.settings.current().model_dir(id)
    }

    /// 模型屏的「选择目录…」：立即生效的路径，先拒绝设置屏里的未保存草稿。
    pub(crate) fn pick_model_dir(&mut self, id: ModelId, cx: &mut Context<Self>) {
        if self.settings.is_dirty() {
            self.apply_effects(
                AppEffects::notice(Notice::warn(crate::i18n::t(L::MODELS_SAVE_FIRST))),
                cx,
            );
            return;
        }
        self.pick_dir(DirTarget::Model(id), cx);
    }

    pub(crate) fn reset_model_dir(&mut self, id: ModelId, cx: &mut Context<Self>) {
        let effects = self.settings.reset_model_dir(id);
        self.apply_effects(effects, cx);
    }

    /// 模型行的悬停：只记状态与世代，渲染侧据此播一次淡入或淡出。
    pub(crate) fn set_model_row_hover(
        &mut self,
        id: ModelId,
        hovered: bool,
        cx: &mut Context<Self>,
    ) {
        if self.downloads.set_hover(id, hovered, Instant::now()) {
            cx.notify();
        }
    }

    pub(crate) fn open_models(&mut self, cx: &mut Context<Self>) {
        self.screen = crate::ui::Screen::Models;
        cx.notify();
    }

    /// 下载哪一行由模型自己决定，不再由“当前选中的角色”推出来。
    pub(crate) fn download_model_id(&mut self, id: ModelId, cx: &mut Context<Self>) {
        let dir = self.model_home_dir(id);
        let effects = self.downloads.start(id, dir);
        self.apply_effects(effects, cx);
    }

    pub(crate) fn download_model(&mut self, which: DownloadTarget, cx: &mut Context<Self>) {
        let id = model_download_id(self.settings.current(), which);
        self.download_model_id(id, cx);
    }

    /// 切默认模型：立即落盘。设置屏还有未保存的改动时不动盘，先让人保存。
    pub(crate) fn set_default_model(&mut self, id: ModelId, cx: &mut Context<Self>) {
        let effects = self.settings.set_default_model(id);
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

    pub(crate) fn cancel_download(&mut self, which: DownloadTarget, cx: &mut Context<Self>) {
        let id = model_download_id(self.settings.current(), which);
        self.cancel_download_id(id, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::{DownloadState, DownloadTarget, model_download_key};
    use crate::app::NoticeKind;
    use crate::app::effects::AppCommand;
    use oneasr_core::ModelId;
    use oneasr_core::settings::Settings;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    #[test]
    fn download_keys_are_per_model_not_per_role() {
        let mut s = Settings::default();
        let asr_key = model_download_key(&s, DownloadTarget::Asr);
        let align_key = model_download_key(&s, DownloadTarget::Aligner);
        assert_ne!(asr_key, align_key, "两个角色必须是两个下载");
        s.select_asr_model(ModelId::Qwen3Asr17B);
        assert_ne!(
            model_download_key(&s, DownloadTarget::Asr),
            asr_key,
            "换尺寸后仍是同一个 key，会把旧模型的下载状态算到新模型头上"
        );
    }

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

        dl.on_progress(key, 42, "42%".into());
        assert_eq!(dl.percent(key), Some(42));

        let fx_done = dl.on_done(key, false, true, "cancelled".into());
        assert!(!dl.is_active(key));
        assert_eq!(
            fx_done.notice.as_ref().map(|n| n.kind),
            Some(NoticeKind::Info),
            "主动取消不能标成 Error"
        );
    }

    #[test]
    fn model_row_hover_bumps_epoch_only_on_real_transitions() {
        let mut dl = DownloadState::default();
        let id = ModelId::Qwen3Asr06B;
        let t0 = Instant::now();

        assert!(dl.set_hover(id, true, t0));
        assert!(!dl.set_hover(id, true, t0 + Duration::from_millis(10)));
        assert_eq!(dl.hover_lift(id).epoch, 1);

        assert!(dl.set_hover(id, false, t0 + Duration::from_millis(40)));
        assert!(!dl.set_hover(id, false, t0 + Duration::from_millis(50)));
        assert_eq!(dl.hover_lift(id).epoch, 2);
        assert!(!dl.hover_lift(id).lifted);
    }
}

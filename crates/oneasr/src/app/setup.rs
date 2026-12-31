use gpui_kit::*;
use oneasr_core::ModelId;

use crate::app::{Notice, OneAsrApp};

pub(super) fn first_setup(welcome_done: bool, opening_with_media: bool) -> bool {
    !welcome_done && !opening_with_media
}

impl OneAsrApp {
    fn mutate_setup(
        &mut self,
        cx: &mut Context<Self>,
        edit: impl FnOnce(&mut crate::ui::setup::SetupState),
    ) {
        if let Some(s) = self.setup.as_mut() {
            edit(s);
        }
        cx.notify();
    }

    pub(crate) fn setup_go(
        &mut self,
        step: crate::ui::setup::SetupStep,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.score_tip_close(cx);
        self.mutate_setup(cx, |s| s.step = step);
    }

    pub(crate) fn setup_next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((step, needs_aligner)) = self.setup.as_ref().map(|s| (s.step, s.needs_aligner()))
        else {
            return;
        };
        if matches!(step, crate::ui::setup::SetupStep::AlignerModel)
            || (step == crate::ui::setup::SetupStep::AsrModel && !needs_aligner)
        {
            self.setup_commit_then_next(window, cx);
            return;
        }
        let next = step
            .next_for(needs_aligner)
            .unwrap_or(crate::ui::setup::SetupStep::Formats);
        self.setup_go(next, window, cx);
    }

    pub(crate) fn setup_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let prev = self
            .setup
            .as_ref()
            .and_then(|s| s.step.prev_for(s.needs_aligner()));
        if let Some(prev) = prev {
            self.setup_go(prev, window, cx);
        } else if self
            .setup
            .as_ref()
            .is_some_and(|s| s.launched_from_settings)
        {
            // 从设置页重新进入的第一步：Esc 回设置，不走首启向导的流程。
            self.setup_back_to_settings(cx);
        }
    }

    pub(crate) fn setup_back_to_settings(&mut self, cx: &mut Context<Self>) {
        self.setup = None;
        self.score_tip_close(cx);
        cx.notify();
    }

    pub(crate) fn setup_set_language(&mut self, lang: &str, cx: &mut Context<Self>) {
        let base = crate::ui::setup::recommended_asr_for_language(lang);
        let settings = self.settings().clone();
        self.mutate_setup(cx, |s| {
            s.language = lang.to_owned();
            s.adopt_asr_base(base, &settings);
            s.aligner = crate::ui::setup::recommended_aligner_for(s.asr_base, lang);
        });
    }

    pub(crate) fn setup_set_format(
        &mut self,
        which: &'static str,
        on: bool,
        cx: &mut Context<Self>,
    ) {
        self.mutate_setup(cx, |s| {
            let count = [
                s.output_srt,
                s.output_txt,
                s.output_vtt,
                s.output_ass,
                s.output_lrc,
                s.output_json,
            ]
            .into_iter()
            .filter(|v| *v)
            .count();
            let can_off = count > 1;
            match which {
                "srt" => s.output_srt = on || (s.output_srt && !can_off),
                "vtt" => s.output_vtt = on || (s.output_vtt && !can_off),
                "ass" => s.output_ass = on || (s.output_ass && !can_off),
                "lrc" => s.output_lrc = on || (s.output_lrc && !can_off),
                "txt" => s.output_txt = on || (s.output_txt && !can_off),
                "json" => s.output_json = on || (s.output_json && !can_off),
                _ => {}
            }
        });
    }

    pub(crate) fn setup_set_asr(&mut self, base: ModelId, cx: &mut Context<Self>) {
        let base = base.asr_base();
        let settings = self.settings().clone();
        self.mutate_setup(cx, |s| {
            if s.asr_base != base {
                // 换卡就把规格、口语净化、内置时间轴三项一起对齐到新卡：
                // 不同卡的规格含义不同（Qwen 是 int8、Cohere 是 Nano），
                // 带着上一张卡的选择走会莫名其妙落到别的规格上。
                s.adopt_asr_base(base, &settings);
            }
            s.aligner = crate::ui::setup::recommended_aligner_for(s.asr_base, &s.language);
        });
    }

    /// 「更多」按钮：其余模型卡展开 / 收起。
    pub(crate) fn setup_toggle_asr_more(&mut self, cx: &mut Context<Self>) {
        self.mutate_setup(cx, |s| s.asr_more_open = !s.asr_more_open);
    }

    pub(crate) fn setup_set_variant(&mut self, on: bool, cx: &mut Context<Self>) {
        self.mutate_setup(cx, |s| s.asr_variant = on);
    }

    pub(crate) fn setup_set_native_timestamps(&mut self, on: bool, cx: &mut Context<Self>) {
        self.mutate_setup(cx, |s| s.native_timestamps = on);
    }

    pub(crate) fn setup_set_clean_mode(&mut self, on: bool, cx: &mut Context<Self>) {
        self.mutate_setup(cx, |s| s.clean_mode = on);
    }

    pub(crate) fn setup_set_aligner(&mut self, id: ModelId, cx: &mut Context<Self>) {
        self.mutate_setup(cx, |s| s.aligner = id);
    }

    pub(crate) fn setup_commit_then_next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(draft) = self.setup.clone() else {
            return;
        };
        match self.settings.apply_setup_draft(&draft) {
            Ok(effects) => {
                self.apply_effects(effects, cx);
                self.setup_go(crate::ui::setup::SetupStep::Download, window, cx);
            }
            Err(notice) => {
                self.notice = Some(notice);
                cx.notify();
            }
        }
    }

    pub(crate) fn setup_download_required(&mut self, cx: &mut Context<Self>) {
        let required = self
            .setup
            .as_ref()
            .map(|s| s.required_models())
            .unwrap_or_default();
        for id in required {
            if !self.model_ready(id) && !self.is_downloading(id.as_str()) {
                self.download_model_id(id, cx);
            }
        }
    }

    pub(crate) fn setup_cancel_download_by_key(&mut self, key: &str, cx: &mut Context<Self>) {
        let effects = self.downloads.cancel_by_key(key);
        self.apply_effects(effects, cx);
    }

    pub(crate) fn setup_finish_to(
        &mut self,
        target: Option<crate::ui::Screen>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.score_tip_close(cx);
        match self.settings.finish_setup() {
            Ok(effects) => {
                self.setup = None;
                if let Some(screen) = target {
                    self.screen = screen;
                    if screen == crate::ui::Screen::Queue {
                        self.queue_focus.focus(window, cx);
                    }
                }
                self.apply_effects(effects, cx);
            }
            Err(notice) => {
                self.notice = Some(notice);
                cx.notify();
            }
        }
    }

    pub(crate) fn restart_setup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.score_tip_close(cx);
        if self.settings.is_dirty() {
            // 设置页有未保存改动时先存/放弃再重跑向导：向导里的
            // 「选目录」等动作会走立即落盘事务，脏态下只会报 save_first，
            // 而向导顶部又不能替用户存盘，所以干脆在这里拦下并指回设置页。
            self.notice = Some(Notice::save_first());
            cx.notify();
            return;
        }
        if self
            .notice
            .as_ref()
            .is_some_and(crate::app::Notice::is_blocked)
        {
            self.notice = None;
        }
        let mut state = crate::ui::setup::SetupState::from_settings(self.settings.current());
        state.launched_from_settings = true;
        self.setup = Some(state);
        self.focus.focus(window, cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::first_setup;

    #[test]
    fn first_launch_opens_the_setup_once() {
        assert!(first_setup(false, false));
        assert!(!first_setup(true, false));
        assert!(!first_setup(false, true), "带文件启动不该被引导挡住");
    }
}

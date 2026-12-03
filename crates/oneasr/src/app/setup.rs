use gpui_kit::*;
use oneasr_core::ModelId;

use crate::app::OneAsrApp;

pub(super) fn first_setup(welcome_done: bool, opening_with_media: bool) -> bool {
    !welcome_done && !opening_with_media
}

impl OneAsrApp {
    fn setup_state_mut(&mut self) -> Option<&mut crate::ui::setup::SetupState> {
        self.setup.as_mut()
    }

    pub(crate) fn setup_go(
        &mut self,
        step: crate::ui::setup::SetupStep,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(s) = self.setup_state_mut() {
            s.step = step;
        }
        cx.notify();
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
        }
        // 第一步不响应 Escape，避免误触跳过首启。
    }

    pub(crate) fn setup_set_language(&mut self, lang: &str, cx: &mut Context<Self>) {
        if let Some(s) = self.setup_state_mut() {
            s.language = lang.to_owned();
            s.asr_base = crate::ui::setup::recommended_asr_for_language(lang);
            s.aligner = crate::ui::setup::recommended_aligner_for(s.asr_base, lang);
        }
        cx.notify();
    }

    pub(crate) fn setup_toggle_more_eu_languages(&mut self, cx: &mut Context<Self>) {
        if let Some(s) = self.setup_state_mut() {
            s.show_all_eu_languages = !s.show_all_eu_languages;
        }
        cx.notify();
    }

    pub(crate) fn setup_set_format(
        &mut self,
        which: &'static str,
        on: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(s) = self.setup_state_mut() {
            // Checkbox 关掉最后一种时后端会拦；这里只接受变 true 或还有其它格式时的 false。
            let count = [s.output_srt, s.output_txt, s.output_vtt, s.output_ass]
                .into_iter()
                .filter(|v| *v)
                .count();
            let can_off = count > 1;
            match which {
                "srt" => s.output_srt = on || (s.output_srt && !can_off),
                "vtt" => s.output_vtt = on || (s.output_vtt && !can_off),
                "ass" => s.output_ass = on || (s.output_ass && !can_off),
                "txt" => s.output_txt = on || (s.output_txt && !can_off),
                _ => {}
            }
        }
        cx.notify();
    }

    pub(crate) fn setup_set_asr(&mut self, base: ModelId, cx: &mut Context<Self>) {
        if let Some(s) = self.setup_state_mut() {
            s.asr_base = base.asr_base();
            s.aligner = crate::ui::setup::recommended_aligner_for(s.asr_base, &s.language);
        }
        cx.notify();
    }

    pub(crate) fn setup_set_quant(&mut self, on: bool, cx: &mut Context<Self>) {
        if let Some(s) = self.setup_state_mut() {
            s.asr_quantized = on;
        }
        cx.notify();
    }

    pub(crate) fn setup_set_fluid_native_timestamps(&mut self, on: bool, cx: &mut Context<Self>) {
        if let Some(s) = self.setup_state_mut() {
            s.fluid_native_timestamps = on;
        }
        cx.notify();
    }

    pub(crate) fn setup_set_fluid_clean_mode(&mut self, on: bool, cx: &mut Context<Self>) {
        if let Some(s) = self.setup_state_mut() {
            s.fluid_clean_mode = on;
        }
        cx.notify();
    }

    pub(crate) fn setup_set_aligner(&mut self, id: ModelId, cx: &mut Context<Self>) {
        if let Some(s) = self.setup_state_mut() {
            s.aligner = id;
        }
        cx.notify();
    }

    /// 第 4 步 → 第 5 步：把草稿统一落盘。失败则停在原步并就地报错。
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

    /// 完成向导：写 welcome_done，关掉向导，切到目标屏并交接焦点。
    pub(crate) fn setup_finish_to(
        &mut self,
        target: Option<crate::ui::Screen>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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

    /// 从说明书/任意页面重新打开设置向导：用当前配置重建草稿，保留已保存设置。
    pub(crate) fn restart_setup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.setup = Some(crate::ui::setup::SetupState::from_settings(
            self.settings.current(),
        ));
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

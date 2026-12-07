use gpui_kit::Context;

use crate::app::effects::{AppCommand, AppEffects};
use crate::app::{Notice, OneAsrApp};
use crate::i18n::{L, t};

impl OneAsrApp {
    pub(crate) fn open_feedback(&mut self, cx: &mut Context<Self>) {
        let report = crate::sysinfo::system_report();
        let mut lines = report.lines();
        let os = lines
            .next()
            .unwrap_or("")
            .trim_start_matches("os: ")
            .to_string();
        let cpu = lines
            .next()
            .unwrap_or("")
            .trim_start_matches("cpu: ")
            .to_string();
        let log = crate::feedback::latest_task_log(
            crate::feedback::DEFAULT_ISSUE_LANG,
            &oneasr_core::paths::data_dir(),
        );
        let settings = self.settings.current();
        let facts = crate::feedback::Facts {
            version: env!("CARGO_PKG_VERSION"),
            backend: &settings.backend,
            vulkan: Some(crate::sysinfo::vulkan_report()),
            dx12: crate::sysinfo::dx12_compiler_report(),
            asr_model: settings.selected_asr_id().as_str(),
            aligner: settings.selected_aligner_id().as_str(),
            os: &os,
            cpu: &cpu,
        };
        let draft = crate::feedback::issue_draft(&facts, log.as_deref());
        let mut effects = AppEffects::default();
        if draft.clipboard.is_empty() {
            effects = effects.with_notice(Notice::warn(t(L::FEEDBACK_NO_LOG)));
        } else {
            effects = effects
                .with_command(AppCommand::CopyClipboard(draft.clipboard))
                .with_notice(Notice::ok(t(L::FEEDBACK_OPENED)));
        }
        effects = effects.with_command(AppCommand::OpenUrl(draft.url));
        self.apply_effects(effects, cx);
    }
}

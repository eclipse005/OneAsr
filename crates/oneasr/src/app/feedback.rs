//! 「反馈问题」的动作：拼一条预填好的 issue，把完整日志放进剪贴板，再打开网页。
//!
//! 只做两件事：写剪贴板、打开 URL（都走 [`AppEffects`]，不直接碰窗口）。不联网、
//! 不带凭证 —— 项目本身没有后端也没有遥测，用户提交之前能看到（也能改）即将
//! 发出去的每一个字。正文固定英文（`feedback::DEFAULT_ISSUE_LANG`），不跟随界面语言。

use gpui_kit::Context;

use crate::app::effects::{AppCommand, AppEffects};
use crate::app::{Notice, OneAsrApp};
use crate::i18n::{L, t};

impl OneAsrApp {
    /// 先写剪贴板再开网页：浏览器抢焦点之后用户回来按 Ctrl+V，内容已经在里面了。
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
        // 剪贴板命令必须在 OpenUrl 前面：浏览器抢焦点后用户回来直接 Ctrl+V。
        effects = effects.with_command(AppCommand::OpenUrl(draft.url));
        self.apply_effects(effects, cx);
    }
}

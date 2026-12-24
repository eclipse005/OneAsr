use std::collections::BTreeSet;
use std::path::PathBuf;

use gpui_kit::ScrollStrategy;
use oneasr_core::ModelId;

use crate::app::Notice;
use crate::app::settings::DirTarget;
use crate::sfx::Sfx;

#[derive(Clone)]
pub(crate) enum AppCommand {
    ProbeDuration {
        id: String,
        path: PathBuf,
    },
    StopTask(String),
    StartDownload {
        model_id: ModelId,
        label: String,
        handle: oneasr_core::DownloadHandle,
    },
    CheckUpdate,
    SmartBreak {
        id: String,
        input: String,
        lang: String,
        limit: u32,
    },
    PickFiles {
        include_scripts: bool,
    },
    PickDir(DirTarget),
    PickTranscript {
        id: String,
    },
    PickSubtitleOpen,
    PickSubtitleSaveAs {
        name: String,
    },
    PickSubtitleExport {
        name: String,
        format: oneasr_core::subtitle::finished::FinishedFormat,
        selected_only: bool,
    },
    PickLinkVideo,
    PickBurnOutput {
        name: String,
    },
    PickStyledAssExport {
        name: String,
    },
    PickHistoryExportDir {
        formats: BTreeSet<String>,
        ids: Vec<String>,
        clear_selection: bool,
    },
    CopyClipboard(String),
    OpenUrl(String),
    OpenPath(PathBuf),
    RevealPath(PathBuf),
    OpenDir(PathBuf),
}

#[derive(Default)]
pub(crate) struct AppEffects {
    pub(crate) notice: Option<Notice>,
    pub(crate) beep: Option<Sfx>,
    pub(crate) save_queue: bool,
    pub(crate) sync_worker: bool,
    pub(crate) sync_ui_lang: bool,
    pub(crate) sync_theme: Option<String>,
    pub(crate) jump_to_queue: bool,
    pub(crate) jump_to_transcript: bool,
    pub(crate) scroll_queue_to: Option<(usize, ScrollStrategy)>,
    pub(crate) scroll_match_to: Option<usize>,
    pub(crate) quit: bool,
    pub(crate) notify: bool,
    pub(crate) commands: Vec<AppCommand>,
}

impl AppEffects {
    pub(crate) fn notify() -> Self {
        Self {
            notify: true,
            ..Default::default()
        }
    }

    pub(crate) fn notice(notice: Notice) -> Self {
        Self {
            notice: Some(notice),
            notify: true,
            ..Default::default()
        }
    }

    pub(crate) fn command(command: AppCommand) -> Self {
        Self {
            commands: vec![command],
            notify: true,
            ..Default::default()
        }
    }

    pub(crate) fn with_notice(mut self, notice: Notice) -> Self {
        self.notice = Some(notice);
        self.notify = true;
        self
    }

    pub(crate) fn with_beep(mut self, sfx: Sfx) -> Self {
        self.beep = Some(sfx);
        self
    }

    pub(crate) fn with_save_queue(mut self) -> Self {
        self.save_queue = true;
        self
    }

    pub(crate) fn with_command(mut self, command: AppCommand) -> Self {
        self.commands.push(command);
        self
    }

    pub(crate) fn merge(&mut self, other: AppEffects) {
        if other.notice.is_some() {
            self.notice = other.notice;
        }
        if other.beep.is_some() {
            self.beep = other.beep;
        }
        self.save_queue |= other.save_queue;
        self.sync_worker |= other.sync_worker;
        self.sync_ui_lang |= other.sync_ui_lang;
        if other.sync_theme.is_some() {
            self.sync_theme = other.sync_theme;
        }
        self.jump_to_queue |= other.jump_to_queue;
        self.jump_to_transcript |= other.jump_to_transcript;
        if other.scroll_match_to.is_some() {
            self.scroll_match_to = other.scroll_match_to;
        }
        if other.scroll_queue_to.is_some() {
            self.scroll_queue_to = other.scroll_queue_to;
        }
        self.quit |= other.quit;
        self.notify |= other.notify;
        self.commands.extend(other.commands);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ConfirmKind {
    Quit {
        running: bool,
    },
    Polish {
        task: String,
    },
    RereadTranscript {
        task: String,
    },
    DeleteHotword {
        group: String,
    },
    ResetSettings,
    ClearTaskLog,
    DeleteHistory,
    DiscardSubtitle {
        open: crate::app::subtitle_edit::SubtitleOpenRequest,
    },
    CloseSubtitle,
    RegenerateSubtitle,
    ReplaceTranscript {
        path: Option<std::path::PathBuf>,
        task: String,
    },
    ResetModelDir {
        id: oneasr_core::ModelId,
    },
    DeleteUserPreset {
        id: String,
    },
}

#[derive(Clone, Debug)]
pub(crate) struct Confirm {
    pub(crate) kind: ConfirmKind,
    pub(crate) title: String,
    pub(crate) body: String,
    pub(crate) primary: String,
    pub(crate) secondary: Option<String>,
    pub(crate) cancel: String,
    pub(crate) primary_danger: bool,
    pub(crate) secondary_danger: bool,
}

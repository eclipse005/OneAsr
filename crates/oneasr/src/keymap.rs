//! 快捷键的唯一注册表与纯函数判定。
//!
//! 运行时分发不调用 `cx.bind_keys` 重新注册（gpui-fast 只有整体
//! `clear_key_bindings`，那会连 gpui-kit 组件自己的导航/输入绑定一起清掉）。
//! 这里把可自定义的字幕编辑/播放/全局帮助命令集中成 `COMMANDS`，每次按键时
//! 读取 `settings.keybindings` 里的稀疏覆盖实时匹配，因此改键立即生效。

use std::collections::BTreeMap;

use gpui_kit::Keystroke;
use oneasr_core::i18n::Str;

use crate::i18n::{L, ShortcutPlatform};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShortcutScope {
    Global,
    SubtitleList,
    Player,
    CueEditing,
    Fullscreen,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShortcutGroup {
    Playback,
    Proofreading,
    TimingAndSplit,
    SelectionAndNav,
    Global,
}

impl ShortcutGroup {
    pub const ALL: [ShortcutGroup; 5] = [
        ShortcutGroup::Playback,
        ShortcutGroup::Proofreading,
        ShortcutGroup::TimingAndSplit,
        ShortcutGroup::SelectionAndNav,
        ShortcutGroup::Global,
    ];

    pub fn label(self) -> Str {
        match self {
            ShortcutGroup::Playback => L::SC_GROUP_PLAYBACK,
            ShortcutGroup::Proofreading => L::SC_GROUP_PROOFREADING,
            ShortcutGroup::TimingAndSplit => L::SC_GROUP_TIMING,
            ShortcutGroup::SelectionAndNav => L::SC_GROUP_SELECTION,
            ShortcutGroup::Global => L::SC_GROUP_GLOBAL,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShortcutHandler {
    TogglePlay,
    SeekBack,
    SeekForward,
    SeekBack5,
    SeekForward5,
    FramePrev,
    FrameNext,
    ShuttleBack,
    ShuttlePause,
    ShuttleForward,
    SpeedDown,
    SpeedUp,
    ToggleMute,
    ToggleLoopCue,
    ToggleFullscreen,
    VolumeUp,
    VolumeDown,
    ReplayCue,
    BeginEdit,
    DeleteCue,
    CopyCueText,
    MergeCues,
    SplitEditAtCursor,
    ContinueEditPrev,
    ContinueEditNext,
    AlignStart,
    AlignEnd,
    SplitAtPlayhead,
    ToggleOffsetPanel,
    NextQualityIssue,
    SelectPrev,
    SelectNext,
    ExtendPrev,
    ExtendNext,
    SelectToStart,
    SelectToEnd,
    ToggleShortcutsSheet,
}

#[derive(Clone, Copy, Debug)]
pub struct CommandSpec {
    pub id: &'static str,
    pub scope: ShortcutScope,
    pub group: ShortcutGroup,
    pub label: Str,
    pub default_mac: &'static str,
    pub default_other: &'static str,
    pub allow_in_input: bool,
    pub editable: bool,
    pub handler: ShortcutHandler,
    /// 固定别名（不进设置页、不可覆盖）：如 F1 始终打开快捷键一览。
    pub aliases: &'static [&'static str],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    pub first: &'static str,
    pub second: &'static str,
    pub chord: KeyChord,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverrideProblem {
    Invalid,
    NotEditable,
    ReservedKey,
    StealsTextInput,
}

/// 归一化按键组合：修饰键 + 小写键名。
///
/// `cmd` 是「主修饰键」：macOS 上是 Cmd，Windows/Linux 上匹配并显示为 Ctrl。
/// 存储统一用 `cmd-...` 表示主修饰键，跨平台读同一份配置也能对上。
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct KeyChord {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub cmd: bool,
    pub key: String,
}

impl KeyChord {
    pub fn parse(source: &str) -> Option<Self> {
        let tokens = tokenize(source);
        if tokens.is_empty() {
            return None;
        }
        let last = tokens.len() - 1;
        let mut chord = KeyChord::default();
        for (ix, token) in tokens.iter().enumerate() {
            let lower = token.to_ascii_lowercase();
            if ix < last {
                match lower.as_str() {
                    "ctrl" | "control" => chord.ctrl = true,
                    "alt" | "option" | "opt" => chord.alt = true,
                    "shift" => chord.shift = true,
                    "cmd" | "command" | "meta" | "platform" | "mod" | "primary" => {
                        chord.cmd = true;
                    }
                    _ => return None,
                }
            } else {
                if is_modifier_token(&lower) {
                    return None;
                }
                chord.key = normalize_key(token)?;
            }
        }
        Some(chord)
    }

    /// 录制用：从真实按键生成归一化组合；纯修饰键返回 None（继续等待）。
    pub fn from_keystroke(keystroke: &Keystroke, platform: ShortcutPlatform) -> Option<Self> {
        if keystroke.is_modifier_key() {
            return None;
        }
        let key = normalize_key(&keystroke.key)?;
        let m = &keystroke.modifiers;
        if m.function {
            return None;
        }
        let (cmd, ctrl) = match platform {
            ShortcutPlatform::Mac => (m.platform, m.control),
            ShortcutPlatform::Other => {
                if m.platform {
                    return None;
                }
                (m.control, false)
            }
        };
        Some(KeyChord {
            ctrl,
            alt: m.alt,
            shift: m.shift,
            cmd,
            key,
        })
    }

    pub fn to_storage_string(&self) -> String {
        let mut parts: Vec<&str> = Vec::new();
        if self.cmd {
            parts.push("cmd");
        }
        if self.ctrl {
            parts.push("ctrl");
        }
        if self.alt {
            parts.push("alt");
        }
        if self.shift {
            parts.push("shift");
        }
        if parts.is_empty() {
            self.key.clone()
        } else {
            format!("{}-{}", parts.join("-"), self.key)
        }
    }

    pub fn format_for(&self, platform: ShortcutPlatform) -> String {
        let mut out = String::new();
        let primary = self.cmd || (matches!(platform, ShortcutPlatform::Other) && self.ctrl);
        if primary {
            out.push_str(match platform {
                ShortcutPlatform::Mac => "Cmd+",
                ShortcutPlatform::Other => "Ctrl+",
            });
        }
        if matches!(platform, ShortcutPlatform::Mac) && self.ctrl {
            out.push_str("Ctrl+");
        }
        if self.alt {
            out.push_str("Alt+");
        }
        if self.shift {
            out.push_str("Shift+");
        }
        out.push_str(&display_key(&self.key));
        out
    }

    pub fn matches(&self, keystroke: &Keystroke) -> bool {
        self.matches_for(keystroke, ShortcutPlatform::current())
    }

    pub fn matches_for(&self, keystroke: &Keystroke, platform: ShortcutPlatform) -> bool {
        let Some(key) = normalize_key(&keystroke.key) else {
            return false;
        };
        if key != self.key {
            return false;
        }
        let m = &keystroke.modifiers;
        if m.function || m.alt != self.alt || m.shift != self.shift {
            return false;
        }
        match platform {
            ShortcutPlatform::Mac => m.platform == self.cmd && m.control == self.ctrl,
            ShortcutPlatform::Other => {
                let expected_ctrl = self.cmd || self.ctrl;
                m.control == expected_ctrl && !m.platform
            }
        }
    }

    /// 比较冲突用：非 macOS 上 cmd/ctrl 都是主修饰键，先归一成同一形状。
    pub fn normalized_for(&self, platform: ShortcutPlatform) -> Self {
        let mut out = self.clone();
        if matches!(platform, ShortcutPlatform::Other) && (out.cmd || out.ctrl) {
            out.cmd = true;
            out.ctrl = false;
        }
        out
    }
}

pub const COMMANDS: &[CommandSpec] = &[
    // ---- 播放 ----
    CommandSpec {
        id: "play-toggle",
        scope: ShortcutScope::Player,
        group: ShortcutGroup::Playback,
        label: L::SC_PLAY_TOGGLE,
        default_mac: "space",
        default_other: "space",
        allow_in_input: false,
        editable: true,
        handler: ShortcutHandler::TogglePlay,
        aliases: &[],
    },
    CommandSpec {
        id: "seek-back",
        scope: ShortcutScope::Player,
        group: ShortcutGroup::Playback,
        label: L::SC_SEEK_BACK,
        default_mac: "left",
        default_other: "left",
        allow_in_input: false,
        editable: true,
        handler: ShortcutHandler::SeekBack,
        aliases: &[],
    },
    CommandSpec {
        id: "seek-forward",
        scope: ShortcutScope::Player,
        group: ShortcutGroup::Playback,
        label: L::SC_SEEK_FORWARD,
        default_mac: "right",
        default_other: "right",
        allow_in_input: false,
        editable: true,
        handler: ShortcutHandler::SeekForward,
        aliases: &[],
    },
    CommandSpec {
        id: "seek-back-5",
        scope: ShortcutScope::Player,
        group: ShortcutGroup::Playback,
        label: L::SC_SEEK_BACK_5,
        default_mac: "shift-left",
        default_other: "shift-left",
        allow_in_input: false,
        editable: true,
        handler: ShortcutHandler::SeekBack5,
        aliases: &[],
    },
    CommandSpec {
        id: "seek-forward-5",
        scope: ShortcutScope::Player,
        group: ShortcutGroup::Playback,
        label: L::SC_SEEK_FORWARD_5,
        default_mac: "shift-right",
        default_other: "shift-right",
        allow_in_input: false,
        editable: true,
        handler: ShortcutHandler::SeekForward5,
        aliases: &[],
    },
    CommandSpec {
        id: "frame-prev",
        scope: ShortcutScope::Player,
        group: ShortcutGroup::Playback,
        label: L::SC_FRAME_PREV,
        default_mac: ",",
        default_other: ",",
        allow_in_input: false,
        editable: true,
        handler: ShortcutHandler::FramePrev,
        aliases: &[],
    },
    CommandSpec {
        id: "frame-next",
        scope: ShortcutScope::Player,
        group: ShortcutGroup::Playback,
        label: L::SC_FRAME_NEXT,
        default_mac: ".",
        default_other: ".",
        allow_in_input: false,
        editable: true,
        handler: ShortcutHandler::FrameNext,
        aliases: &[],
    },
    CommandSpec {
        id: "shuttle-back",
        scope: ShortcutScope::Player,
        group: ShortcutGroup::Playback,
        label: L::SC_SHUTTLE_BACK,
        default_mac: "shift-j",
        default_other: "shift-j",
        allow_in_input: false,
        editable: true,
        handler: ShortcutHandler::ShuttleBack,
        aliases: &[],
    },
    CommandSpec {
        id: "shuttle-pause",
        scope: ShortcutScope::Player,
        group: ShortcutGroup::Playback,
        label: L::SC_SHUTTLE_PAUSE,
        default_mac: "shift-k",
        default_other: "shift-k",
        allow_in_input: false,
        editable: true,
        handler: ShortcutHandler::ShuttlePause,
        aliases: &[],
    },
    CommandSpec {
        id: "shuttle-forward",
        scope: ShortcutScope::Player,
        group: ShortcutGroup::Playback,
        label: L::SC_SHUTTLE_FORWARD,
        default_mac: "shift-l",
        default_other: "shift-l",
        allow_in_input: false,
        editable: true,
        handler: ShortcutHandler::ShuttleForward,
        aliases: &[],
    },
    CommandSpec {
        id: "speed-down",
        scope: ShortcutScope::Player,
        group: ShortcutGroup::Playback,
        label: L::SC_SPEED_DOWN,
        default_mac: "-",
        default_other: "-",
        allow_in_input: false,
        editable: true,
        handler: ShortcutHandler::SpeedDown,
        aliases: &[],
    },
    CommandSpec {
        id: "speed-up",
        scope: ShortcutScope::Player,
        group: ShortcutGroup::Playback,
        label: L::SC_SPEED_UP,
        default_mac: "=",
        default_other: "=",
        allow_in_input: false,
        editable: true,
        handler: ShortcutHandler::SpeedUp,
        aliases: &[],
    },
    CommandSpec {
        id: "mute-toggle",
        scope: ShortcutScope::Player,
        group: ShortcutGroup::Playback,
        label: L::SC_MUTE_TOGGLE,
        default_mac: "m",
        default_other: "m",
        allow_in_input: false,
        editable: true,
        handler: ShortcutHandler::ToggleMute,
        aliases: &[],
    },
    CommandSpec {
        id: "loop-cue",
        scope: ShortcutScope::Player,
        group: ShortcutGroup::Playback,
        label: L::SC_LOOP_CUE,
        default_mac: "l",
        default_other: "l",
        allow_in_input: false,
        editable: true,
        handler: ShortcutHandler::ToggleLoopCue,
        aliases: &[],
    },
    CommandSpec {
        id: "fullscreen-toggle",
        scope: ShortcutScope::Player,
        group: ShortcutGroup::Playback,
        label: L::SC_FULLSCREEN_TOGGLE,
        default_mac: "f",
        default_other: "f",
        allow_in_input: false,
        editable: true,
        handler: ShortcutHandler::ToggleFullscreen,
        aliases: &[],
    },
    CommandSpec {
        id: "replay-cue",
        scope: ShortcutScope::Player,
        group: ShortcutGroup::Playback,
        label: L::SC_REPLAY_CUE,
        default_mac: "r",
        default_other: "r",
        allow_in_input: false,
        editable: true,
        handler: ShortcutHandler::ReplayCue,
        aliases: &[],
    },
    CommandSpec {
        id: "volume-up",
        scope: ShortcutScope::Fullscreen,
        group: ShortcutGroup::Playback,
        label: L::SC_VOLUME_UP,
        default_mac: "up",
        default_other: "up",
        allow_in_input: false,
        editable: true,
        handler: ShortcutHandler::VolumeUp,
        aliases: &[],
    },
    CommandSpec {
        id: "volume-down",
        scope: ShortcutScope::Fullscreen,
        group: ShortcutGroup::Playback,
        label: L::SC_VOLUME_DOWN,
        default_mac: "down",
        default_other: "down",
        allow_in_input: false,
        editable: true,
        handler: ShortcutHandler::VolumeDown,
        aliases: &[],
    },
    // ---- 校对 ----
    CommandSpec {
        id: "cue-edit",
        scope: ShortcutScope::SubtitleList,
        group: ShortcutGroup::Proofreading,
        label: L::SC_CUE_EDIT,
        default_mac: "enter",
        default_other: "enter",
        allow_in_input: false,
        editable: true,
        handler: ShortcutHandler::BeginEdit,
        aliases: &["f2"],
    },
    CommandSpec {
        id: "cue-delete",
        scope: ShortcutScope::SubtitleList,
        group: ShortcutGroup::Proofreading,
        label: L::SC_CUE_DELETE,
        default_mac: "delete",
        default_other: "delete",
        allow_in_input: false,
        editable: true,
        handler: ShortcutHandler::DeleteCue,
        aliases: &["backspace"],
    },
    CommandSpec {
        id: "cue-copy",
        scope: ShortcutScope::SubtitleList,
        group: ShortcutGroup::Proofreading,
        label: L::SC_CUE_COPY,
        default_mac: "cmd-c",
        default_other: "ctrl-c",
        allow_in_input: false,
        editable: true,
        handler: ShortcutHandler::CopyCueText,
        aliases: &[],
    },
    CommandSpec {
        id: "cue-merge",
        scope: ShortcutScope::SubtitleList,
        group: ShortcutGroup::Proofreading,
        label: L::SC_CUE_MERGE,
        default_mac: "cmd-shift-m",
        default_other: "ctrl-shift-m",
        allow_in_input: false,
        editable: true,
        handler: ShortcutHandler::MergeCues,
        aliases: &[],
    },
    CommandSpec {
        id: "cue-continue-prev",
        scope: ShortcutScope::CueEditing,
        group: ShortcutGroup::Proofreading,
        label: L::SC_CUE_CONTINUE_PREV,
        default_mac: "alt-up",
        default_other: "alt-up",
        allow_in_input: true,
        editable: true,
        handler: ShortcutHandler::ContinueEditPrev,
        aliases: &[],
    },
    CommandSpec {
        id: "cue-continue-next",
        scope: ShortcutScope::CueEditing,
        group: ShortcutGroup::Proofreading,
        label: L::SC_CUE_CONTINUE_NEXT,
        default_mac: "alt-down",
        default_other: "alt-down",
        allow_in_input: true,
        editable: true,
        handler: ShortcutHandler::ContinueEditNext,
        aliases: &[],
    },
    CommandSpec {
        id: "cue-split-edit",
        scope: ShortcutScope::CueEditing,
        group: ShortcutGroup::Proofreading,
        label: L::SC_CUE_SPLIT_EDIT,
        default_mac: "enter",
        default_other: "enter",
        allow_in_input: true,
        editable: true,
        handler: ShortcutHandler::SplitEditAtCursor,
        aliases: &[],
    },
    CommandSpec {
        id: "next-quality-issue",
        scope: ShortcutScope::SubtitleList,
        group: ShortcutGroup::Proofreading,
        label: L::SC_NEXT_QUALITY_ISSUE,
        default_mac: "cmd-e",
        default_other: "ctrl-e",
        allow_in_input: false,
        editable: true,
        handler: ShortcutHandler::NextQualityIssue,
        aliases: &[],
    },
    // ---- 时间与拆分 ----
    CommandSpec {
        id: "align-start",
        scope: ShortcutScope::SubtitleList,
        group: ShortcutGroup::TimingAndSplit,
        label: L::SC_ALIGN_START,
        default_mac: "[",
        default_other: "[",
        allow_in_input: false,
        editable: true,
        handler: ShortcutHandler::AlignStart,
        aliases: &[],
    },
    CommandSpec {
        id: "align-end",
        scope: ShortcutScope::SubtitleList,
        group: ShortcutGroup::TimingAndSplit,
        label: L::SC_ALIGN_END,
        default_mac: "]",
        default_other: "]",
        allow_in_input: false,
        editable: true,
        handler: ShortcutHandler::AlignEnd,
        aliases: &[],
    },
    CommandSpec {
        id: "split-at-playhead",
        scope: ShortcutScope::SubtitleList,
        group: ShortcutGroup::TimingAndSplit,
        label: L::SC_SPLIT_AT_PLAYHEAD,
        default_mac: "s",
        default_other: "s",
        allow_in_input: false,
        editable: true,
        handler: ShortcutHandler::SplitAtPlayhead,
        aliases: &[],
    },
    CommandSpec {
        id: "offset-panel",
        scope: ShortcutScope::SubtitleList,
        group: ShortcutGroup::TimingAndSplit,
        label: L::SC_OFFSET_PANEL,
        default_mac: "cmd-t",
        default_other: "ctrl-t",
        allow_in_input: false,
        editable: true,
        handler: ShortcutHandler::ToggleOffsetPanel,
        aliases: &[],
    },
    // ---- 选择与导航 ----
    CommandSpec {
        id: "select-prev",
        scope: ShortcutScope::SubtitleList,
        group: ShortcutGroup::SelectionAndNav,
        label: L::SC_SELECT_PREV,
        default_mac: "up",
        default_other: "up",
        allow_in_input: false,
        editable: true,
        handler: ShortcutHandler::SelectPrev,
        aliases: &[],
    },
    CommandSpec {
        id: "select-next",
        scope: ShortcutScope::SubtitleList,
        group: ShortcutGroup::SelectionAndNav,
        label: L::SC_SELECT_NEXT,
        default_mac: "down",
        default_other: "down",
        allow_in_input: false,
        editable: true,
        handler: ShortcutHandler::SelectNext,
        aliases: &[],
    },
    CommandSpec {
        id: "extend-prev",
        scope: ShortcutScope::SubtitleList,
        group: ShortcutGroup::SelectionAndNav,
        label: L::SC_EXTEND_PREV,
        default_mac: "shift-up",
        default_other: "shift-up",
        allow_in_input: false,
        editable: true,
        handler: ShortcutHandler::ExtendPrev,
        aliases: &[],
    },
    CommandSpec {
        id: "extend-next",
        scope: ShortcutScope::SubtitleList,
        group: ShortcutGroup::SelectionAndNav,
        label: L::SC_EXTEND_NEXT,
        default_mac: "shift-down",
        default_other: "shift-down",
        allow_in_input: false,
        editable: true,
        handler: ShortcutHandler::ExtendNext,
        aliases: &[],
    },
    CommandSpec {
        id: "select-to-start",
        scope: ShortcutScope::SubtitleList,
        group: ShortcutGroup::SelectionAndNav,
        label: L::SC_SELECT_TO_START,
        default_mac: "shift-home",
        default_other: "shift-home",
        allow_in_input: false,
        editable: true,
        handler: ShortcutHandler::SelectToStart,
        aliases: &[],
    },
    CommandSpec {
        id: "select-to-end",
        scope: ShortcutScope::SubtitleList,
        group: ShortcutGroup::SelectionAndNav,
        label: L::SC_SELECT_TO_END,
        default_mac: "shift-end",
        default_other: "shift-end",
        allow_in_input: false,
        editable: true,
        handler: ShortcutHandler::SelectToEnd,
        aliases: &[],
    },
    // ---- 全局 ----
    CommandSpec {
        id: "shortcuts-toggle",
        scope: ShortcutScope::Global,
        group: ShortcutGroup::Global,
        label: L::SC_SHORTCUTS_TOGGLE,
        default_mac: "cmd-/",
        default_other: "ctrl-/",
        allow_in_input: true,
        editable: true,
        handler: ShortcutHandler::ToggleShortcutsSheet,
        aliases: &["f1"],
    },
];

pub fn command_by_id(id: &str) -> Option<&'static CommandSpec> {
    COMMANDS.iter().find(|spec| spec.id == id)
}

pub fn default_chord(spec: &CommandSpec, platform: ShortcutPlatform) -> KeyChord {
    let raw = match platform {
        ShortcutPlatform::Mac => spec.default_mac,
        ShortcutPlatform::Other => spec.default_other,
    };
    KeyChord::parse(raw)
        .or_else(|| KeyChord::parse(spec.default_mac))
        .or_else(|| KeyChord::parse(spec.default_other))
        .unwrap_or_default()
}

/// 生效键位：合法覆盖优先，非法覆盖回落默认（危险覆盖永不生效）。
pub fn effective_chord(
    spec: &CommandSpec,
    overrides: &BTreeMap<String, String>,
    platform: ShortcutPlatform,
) -> KeyChord {
    let default = default_chord(spec, platform);
    let Some(raw) = overrides.get(spec.id) else {
        return default;
    };
    let Some(chord) = KeyChord::parse(raw) else {
        return default;
    };
    if validate_override(spec, &chord).is_err() {
        return default;
    }
    chord
}

/// 输入框先处理输入法和换行，再通过 PressEnter 区分普通回车和组合回车。
pub fn split_on_enter(overrides: &BTreeMap<String, String>, secondary: bool) -> bool {
    let platform = ShortcutPlatform::current();
    let Some(spec) = command_by_id("cue-split-edit") else {
        return false;
    };
    let chord = effective_chord(spec, overrides, platform).normalized_for(platform);
    chord
        == KeyChord {
            key: "enter".into(),
            cmd: secondary,
            ..Default::default()
        }
        .normalized_for(platform)
}

pub fn shortcut_hint(id: &str, overrides: &BTreeMap<String, String>) -> String {
    shortcut_hint_for(id, overrides, ShortcutPlatform::current())
}

pub fn shortcut_hint_for(
    id: &str,
    overrides: &BTreeMap<String, String>,
    platform: ShortcutPlatform,
) -> String {
    command_by_id(id)
        .map(|spec| effective_chord(spec, overrides, platform).format_for(platform))
        .unwrap_or_default()
}

/// `main.rs` 用 `cx.bind_keys` 静态注册的固定快捷键（不可被自定义覆盖顶掉）。
/// 配置跨平台共用一份，撞上 Mac 或 Windows/Linux 任一侧的静态绑定都算保留。
const STATIC_RESERVED_MAC: &[&str] = &[
    "cmd-s",
    "cmd-z",
    "cmd-shift-z",
    "cmd-a",
    "cmd-f",
    "cmd-shift-f",
    "cmd-o",
    "cmd-shift-a",
];
const STATIC_RESERVED_OTHER: &[&str] = &[
    "cmd-s",
    "cmd-z",
    "cmd-shift-z",
    "cmd-a",
    "cmd-f",
    "ctrl-h",
    "cmd-o",
    "cmd-shift-a",
];

fn collides_with_static_reserved(chord: &KeyChord) -> bool {
    let mac = chord.normalized_for(ShortcutPlatform::Mac);
    let other = chord.normalized_for(ShortcutPlatform::Other);
    STATIC_RESERVED_MAC.iter().any(|raw| {
        KeyChord::parse(raw).is_some_and(|c| c.normalized_for(ShortcutPlatform::Mac) == mac)
    }) || STATIC_RESERVED_OTHER.iter().any(|raw| {
        KeyChord::parse(raw).is_some_and(|c| c.normalized_for(ShortcutPlatform::Other) == other)
    })
}

pub fn validate_override(spec: &CommandSpec, chord: &KeyChord) -> Result<(), OverrideProblem> {
    if !spec.editable {
        return Err(OverrideProblem::NotEditable);
    }
    if chord.key.is_empty() {
        return Err(OverrideProblem::Invalid);
    }
    if matches!(chord.key.as_str(), "escape" | "tab") || collides_with_static_reserved(chord) {
        return Err(OverrideProblem::ReservedKey);
    }
    if spec.allow_in_input {
        let has_safe_modifier = chord.cmd || chord.ctrl || chord.alt;
        if !has_safe_modifier {
            if matches!(spec.handler, ShortcutHandler::SplitEditAtCursor)
                && chord.key == "enter"
                && !chord.shift
            {
                return Ok(());
            }
            let single_char = chord.key.chars().count() == 1;
            let named_editing = matches!(
                chord.key.as_str(),
                "space"
                    | "enter"
                    | "backspace"
                    | "delete"
                    | "up"
                    | "down"
                    | "left"
                    | "right"
                    | "home"
                    | "end"
                    | "pageup"
                    | "pagedown"
            );
            if single_char || named_editing {
                return Err(OverrideProblem::StealsTextInput);
            }
        }
    }
    Ok(())
}

pub fn detect_conflicts(
    specs: &[CommandSpec],
    overrides: &BTreeMap<String, String>,
    platform: ShortcutPlatform,
) -> Vec<Conflict> {
    let mut entries: Vec<(&'static str, ShortcutScope, KeyChord)> = Vec::new();
    for spec in specs {
        entries.push((
            spec.id,
            spec.scope,
            effective_chord(spec, overrides, platform).normalized_for(platform),
        ));
        for alias in spec.aliases {
            if let Some(chord) = KeyChord::parse(alias) {
                entries.push((spec.id, spec.scope, chord.normalized_for(platform)));
            }
        }
    }
    let mut conflicts = Vec::new();
    for i in 0..entries.len() {
        for j in (i + 1)..entries.len() {
            let (a, scope_a, ca) = &entries[i];
            let (b, scope_b, cb) = &entries[j];
            if a == b
                || ca.key.is_empty()
                || cb.key.is_empty()
                || ca != cb
                || !scopes_overlap(*scope_a, *scope_b)
            {
                continue;
            }
            let (first, second) = if a < b { (*a, *b) } else { (*b, *a) };
            let duplicate = conflicts
                .iter()
                .any(|c: &Conflict| c.first == first && c.second == second && c.chord == *ca);
            if !duplicate {
                conflicts.push(Conflict {
                    first,
                    second,
                    chord: ca.clone(),
                });
            }
        }
    }
    conflicts
}

/// 同一按键能否在同一时刻被两个作用域同时看到。
fn scopes_overlap(a: ShortcutScope, b: ShortcutScope) -> bool {
    if a == b {
        return true;
    }
    if matches!(a, ShortcutScope::Global) || matches!(b, ShortcutScope::Global) {
        return true;
    }
    matches!(
        (a, b),
        (ShortcutScope::Player, ShortcutScope::SubtitleList)
            | (ShortcutScope::SubtitleList, ShortcutScope::Player)
            | (ShortcutScope::Player, ShortcutScope::Fullscreen)
            | (ShortcutScope::Fullscreen, ShortcutScope::Player)
    )
}

pub fn match_command(
    keystroke: &Keystroke,
    scopes: &[ShortcutScope],
    text_input_focused: bool,
    overrides: &BTreeMap<String, String>,
    platform: ShortcutPlatform,
) -> Option<&'static CommandSpec> {
    let current = ShortcutPlatform::current();
    let matches = |chord: &KeyChord| {
        if platform == current {
            chord.matches(keystroke)
        } else {
            chord.matches_for(keystroke, platform)
        }
    };
    for scope in scopes {
        for spec in COMMANDS.iter().filter(|spec| spec.scope == *scope) {
            if text_input_focused && !spec.allow_in_input {
                continue;
            }
            let chord = effective_chord(spec, overrides, platform);
            if matches(&chord) {
                return Some(spec);
            }
            for alias in spec.aliases {
                if let Some(alias_chord) = KeyChord::parse(alias)
                    && matches(&alias_chord)
                {
                    return Some(spec);
                }
            }
        }
    }
    None
}

fn tokenize(source: &str) -> Vec<String> {
    let trimmed = source.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    if trimmed == "-" || trimmed == "+" {
        return vec![trimmed.to_owned()];
    }
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut chars = trimmed.chars().peekable();
    while let Some(c) = chars.next() {
        if (c == '-' || c == '+') && !current.is_empty() {
            tokens.push(std::mem::take(&mut current));
            if chars.peek().is_none() {
                tokens.push(c.to_string());
            }
            continue;
        }
        current.push(c);
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

fn is_modifier_token(lower: &str) -> bool {
    matches!(
        lower,
        "ctrl"
            | "control"
            | "alt"
            | "option"
            | "opt"
            | "shift"
            | "cmd"
            | "command"
            | "meta"
            | "platform"
            | "mod"
            | "primary"
    )
}

fn normalize_key(raw: &str) -> Option<String> {
    if raw == " " {
        return Some("space".to_owned());
    }
    let lower = raw.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }
    let key = match lower.as_str() {
        "space" | "spacebar" => "space",
        "esc" => "escape",
        "return" => "enter",
        "del" => "delete",
        "arrowup" => "up",
        "arrowdown" => "down",
        "arrowleft" => "left",
        "arrowright" => "right",
        other => other,
    };
    Some(key.to_owned())
}

fn display_key(key: &str) -> String {
    match key {
        "space" => "Space".to_owned(),
        "left" => "Left".to_owned(),
        "right" => "Right".to_owned(),
        "up" => "Up".to_owned(),
        "down" => "Down".to_owned(),
        "enter" => "Enter".to_owned(),
        "escape" => "Esc".to_owned(),
        "delete" => "Delete".to_owned(),
        "backspace" => "Backspace".to_owned(),
        "home" => "Home".to_owned(),
        "end" => "End".to_owned(),
        "tab" => "Tab".to_owned(),
        other => {
            if other.chars().count() == 1 {
                other.to_ascii_uppercase()
            } else if let Some(rest) = other.strip_prefix('f')
                && !rest.is_empty()
                && rest.chars().all(|c| c.is_ascii_digit())
            {
                format!("F{rest}")
            } else {
                other.to_owned()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::ShortcutPlatform::{Mac, Other};
    use std::collections::BTreeMap;

    fn keystroke(source: &'static str) -> Keystroke {
        Keystroke::parse(source).expect("valid keystroke")
    }

    #[test]
    fn every_registered_default_parses_and_formats() {
        for spec in COMMANDS {
            for platform in [Mac, Other] {
                let chord = default_chord(spec, platform);
                assert!(
                    !chord.key.is_empty(),
                    "{} 在 {platform:?} 上默认键位解析失败",
                    spec.id
                );
                let hint = chord.format_for(platform);
                assert!(!hint.is_empty(), "{} 缺少显示文本", spec.id);
                let round = KeyChord::parse(&chord.to_storage_string())
                    .unwrap_or_else(|| panic!("{} 存储串无法读回", spec.id));
                assert_eq!(
                    round.normalized_for(platform),
                    chord.normalized_for(platform)
                );
            }
            assert!(!spec.label.zh.trim().is_empty(), "{} 缺中文标签", spec.id);
            assert!(!spec.label.en.trim().is_empty(), "{} 缺英文标签", spec.id);
        }
    }

    #[test]
    fn default_commands_do_not_conflict_with_each_other() {
        for platform in [Mac, Other] {
            let overrides = BTreeMap::new();
            let conflicts = detect_conflicts(COMMANDS, &overrides, platform);
            assert!(
                conflicts.is_empty(),
                "{platform:?} 上默认快捷键互相冲突：{conflicts:?}"
            );
        }
    }

    #[test]
    fn parse_and_format_follow_repo_shortcut_conventions() {
        let chord = KeyChord::parse("cmd-shift-m").expect("parse");
        assert_eq!(chord.format_for(Mac), "Cmd+Shift+M");
        assert_eq!(chord.format_for(Other), "Ctrl+Shift+M");
        assert_eq!(chord.to_storage_string(), "cmd-shift-m");

        let plus_form = KeyChord::parse("Ctrl+Shift+M").expect("plus syntax");
        assert_eq!(plus_form.normalized_for(Other), chord.normalized_for(Other));

        let ctrl = KeyChord::parse("ctrl-enter").expect("ctrl");
        assert_eq!(ctrl.format_for(Mac), "Ctrl+Enter");
        assert_eq!(ctrl.format_for(Other), "Ctrl+Enter");

        let minus = KeyChord::parse("-").expect("minus key");
        assert_eq!(minus.key, "-");
        assert_eq!(minus.format_for(Other), "-");

        assert_eq!(KeyChord::parse("space").unwrap().format_for(Other), "Space");
        assert_eq!(
            KeyChord::parse("shift-left").unwrap().format_for(Mac),
            "Shift+Left"
        );
        assert_eq!(KeyChord::parse("f1").unwrap().format_for(Other), "F1");
        assert!(KeyChord::parse("ctrl-shift").is_none());
        assert!(KeyChord::parse("bogus-m").is_none());
    }

    #[test]
    fn key_chord_matches_platform_primary_modifier() {
        let cmd_m = KeyChord::parse("cmd-shift-m").expect("chord");
        assert!(cmd_m.matches_for(&keystroke("cmd-shift-m"), Mac));
        assert!(!cmd_m.matches_for(&keystroke("ctrl-shift-m"), Mac));
        assert!(cmd_m.matches_for(&keystroke("ctrl-shift-m"), Other));
        assert!(!cmd_m.matches_for(&keystroke("cmd-shift-m"), Other));

        let ctrl_m = KeyChord::parse("ctrl-shift-m").expect("chord");
        assert!(ctrl_m.matches_for(&keystroke("ctrl-shift-m"), Mac));
        assert!(ctrl_m.matches_for(&keystroke("ctrl-shift-m"), Other));

        let space = KeyChord::parse("space").expect("space");
        assert!(space.matches_for(&keystroke("space"), Other));
        assert!(space.matches_for(&keystroke(" "), Other));
    }

    #[test]
    fn effective_chord_prefers_override_and_falls_back_for_invalid() {
        let spec = command_by_id("play-toggle").expect("play-toggle");
        let mut overrides = BTreeMap::new();
        assert_eq!(
            effective_chord(spec, &overrides, Other).format_for(Other),
            "Space"
        );
        overrides.insert(spec.id.to_owned(), "shift-p".to_owned());
        assert_eq!(
            effective_chord(spec, &overrides, Other).format_for(Other),
            "Shift+P"
        );
        assert_eq!(
            effective_chord(spec, &overrides, Mac).format_for(Mac),
            "Shift+P"
        );
        // 危险覆盖对 allow_in_input 命令永远不生效。
        let edit = command_by_id("cue-continue-next").expect("cue-continue-next");
        let mut bad = BTreeMap::new();
        bad.insert(edit.id.to_owned(), "k".to_owned());
        assert_eq!(
            effective_chord(edit, &bad, Other).format_for(Other),
            "Alt+Down"
        );
    }

    #[test]
    fn shortcut_hint_renders_live_effective_chords() {
        let mut overrides = BTreeMap::new();
        assert_eq!(
            shortcut_hint_for("cue-merge", &overrides, Other),
            "Ctrl+Shift+M"
        );
        assert_eq!(
            shortcut_hint_for("cue-merge", &overrides, Mac),
            "Cmd+Shift+M"
        );
        assert_eq!(shortcut_hint_for("play-toggle", &overrides, Other), "Space");
        assert_eq!(
            shortcut_hint_for("shortcuts-toggle", &overrides, Other),
            "Ctrl+/"
        );
        overrides.insert("cue-merge".to_owned(), "cmd-alt-m".to_owned());
        assert_eq!(
            shortcut_hint_for("cue-merge", &overrides, Other),
            "Ctrl+Alt+M"
        );
        assert_eq!(shortcut_hint_for("cue-merge", &overrides, Mac), "Cmd+Alt+M");
        assert_eq!(shortcut_hint_for("missing-id", &overrides, Other), "");
    }

    #[test]
    fn detect_conflicts_finds_override_collisions_and_alias_collisions() {
        let mut overrides = BTreeMap::new();
        overrides.insert("seek-back".to_owned(), "space".to_owned());
        let conflicts = detect_conflicts(COMMANDS, &overrides, Other);
        let pair = conflicts
            .iter()
            .find(|c| {
                (c.first == "seek-back" && c.second == "play-toggle")
                    || (c.first == "play-toggle" && c.second == "seek-back")
            })
            .expect("override colliding with play-toggle");
        assert_eq!(pair.chord.format_for(Other), "Space");

        let mut alias_override = BTreeMap::new();
        alias_override.insert("seek-back".to_owned(), "f2".to_owned());
        let conflicts = detect_conflicts(COMMANDS, &alias_override, Other);
        assert!(
            conflicts.iter().any(|c| {
                (c.first == "seek-back" && c.second == "cue-edit")
                    || (c.first == "cue-edit" && c.second == "seek-back")
            }),
            "覆盖撞上 cue-edit 的固定别名 F2 也要报冲突：{conflicts:?}"
        );

        let mut no_conflict = BTreeMap::new();
        no_conflict.insert("seek-back".to_owned(), "shift-p".to_owned());
        assert!(detect_conflicts(COMMANDS, &no_conflict, Other).is_empty());
    }

    #[test]
    fn validate_override_blocks_dangerous_or_reserved_bindings() {
        let edit = command_by_id("cue-continue-next").expect("cue-continue-next");
        for bad in ["k", "7", "space", "enter", "up", "shift-k"] {
            let chord = KeyChord::parse(bad).expect("chord");
            assert_eq!(
                validate_override(edit, &chord),
                Err(OverrideProblem::StealsTextInput),
                "{bad} 会抢走输入框按键"
            );
        }
        for good in ["ctrl-k", "cmd-k", "alt-k"] {
            let chord = KeyChord::parse(good).expect("chord");
            assert_eq!(validate_override(edit, &chord), Ok(()), "{good} 应允许");
        }
        for reserved in ["escape", "tab"] {
            let chord = KeyChord::parse(reserved).expect("chord");
            assert_eq!(
                validate_override(edit, &chord),
                Err(OverrideProblem::ReservedKey)
            );
        }
        let player = command_by_id("play-toggle").expect("play-toggle");
        let bare = KeyChord::parse("p").expect("chord");
        assert_eq!(validate_override(player, &bare), Ok(()));
    }

    #[test]
    fn validate_override_reserves_main_rs_static_shortcuts() {
        // 与 main.rs `bind_app_keys` 中静态绑定的组合一一对应。
        let reserved = [
            "cmd-s",       // Save
            "cmd-z",       // Undo
            "cmd-shift-z", // Redo
            "cmd-a",       // Select All
            "cmd-f",       // Find
            "ctrl-h",      // Replace (Windows/Linux)
            "cmd-shift-f", // Replace (macOS)
            "cmd-o",       // Open Media
            "cmd-shift-a", // Start All
        ];
        let specs = [
            command_by_id("play-toggle").expect("play-toggle"),
            command_by_id("shortcuts-toggle").expect("shortcuts-toggle"),
            command_by_id("cue-edit").expect("cue-edit"),
        ];
        for spec in specs {
            for raw in reserved {
                let chord = KeyChord::parse(raw).expect("static chord");
                assert_eq!(
                    validate_override(spec, &chord),
                    Err(OverrideProblem::ReservedKey),
                    "{} 不应允许覆盖静态快捷键 {raw}",
                    spec.id
                );
            }
            // 非 mac 平台 ctrl 也是主修饰键：ctrl-s 同样撞上静态保存。
            let ctrl_s = KeyChord::parse("ctrl-s").expect("ctrl-s");
            assert_eq!(
                validate_override(spec, &ctrl_s),
                Err(OverrideProblem::ReservedKey)
            );
        }

        // 未与静态绑定撞车的组合仍然允许。
        let player = command_by_id("play-toggle").expect("play-toggle");
        for ok in ["cmd-shift-o", "cmd-b", "alt-s"] {
            let chord = KeyChord::parse(ok).expect("chord");
            assert_eq!(validate_override(player, &chord), Ok(()), "{ok} 应允许");
        }
    }

    #[test]
    fn static_reserved_chords_leave_all_command_defaults_valid() {
        for spec in COMMANDS {
            for platform in [Mac, Other] {
                let chord = default_chord(spec, platform);
                assert_eq!(
                    validate_override(spec, &chord),
                    Ok(()),
                    "{} 在 {platform:?} 上的默认键位不能撞上静态保留键",
                    spec.id
                );
            }
        }

        // 配置里已有撞静态键的历史覆盖：effective_chord 必须回落默认。
        let spec = command_by_id("play-toggle").expect("play-toggle");
        let mut overrides = BTreeMap::new();
        overrides.insert(spec.id.to_owned(), "cmd-s".to_owned());
        assert_eq!(
            effective_chord(spec, &overrides, Other),
            default_chord(spec, Other)
        );
        assert_eq!(
            effective_chord(spec, &overrides, Mac),
            default_chord(spec, Mac)
        );

        let zh =
            crate::i18n::sc_problem(OverrideProblem::ReservedKey, oneasr_core::i18n::UiLang::Zh);
        let en =
            crate::i18n::sc_problem(OverrideProblem::ReservedKey, oneasr_core::i18n::UiLang::En);
        assert!(zh.contains("保留") && zh.contains("不能绑定"), "{zh}");
        assert!(en.contains("reserved") && en.contains("shortcut"), "{en}");
    }

    #[test]
    fn match_command_respects_scopes_input_guard_and_live_overrides() {
        let overrides = BTreeMap::new();
        let space = keystroke("space");
        let matched = match_command(&space, &[ShortcutScope::Player], false, &overrides, Other)
            .expect("player space");
        assert_eq!(matched.id, "play-toggle");
        assert!(
            match_command(&space, &[ShortcutScope::Player], true, &overrides, Other).is_none(),
            "输入框聚焦时 Player 命令必须让位"
        );

        let alt_down = keystroke("alt-down");
        let edit_match = match_command(
            &alt_down,
            &[ShortcutScope::CueEditing],
            true,
            &overrides,
            Other,
        )
        .expect("cue editing allows in input");
        assert_eq!(edit_match.handler, ShortcutHandler::ContinueEditNext);

        let f1 = keystroke("f1");
        let global = match_command(&f1, &[ShortcutScope::Global], false, &overrides, Other)
            .expect("F1 alias");
        assert_eq!(global.handler, ShortcutHandler::ToggleShortcutsSheet);

        let f2 = keystroke("f2");
        let alias = match_command(
            &f2,
            &[ShortcutScope::SubtitleList],
            false,
            &overrides,
            Other,
        )
        .expect("F2 alias");
        assert_eq!(alias.handler, ShortcutHandler::BeginEdit);

        let ctrl_t = keystroke("ctrl-t");
        let offset = match_command(
            &ctrl_t,
            &[ShortcutScope::SubtitleList],
            false,
            &overrides,
            Other,
        )
        .expect("ctrl-t");
        assert_eq!(offset.handler, ShortcutHandler::ToggleOffsetPanel);

        // 热更新：覆盖表一改，旧键立刻失效、新键立刻生效。
        let mut rebound = BTreeMap::new();
        rebound.insert("play-toggle".to_owned(), "shift-p".to_owned());
        assert!(
            match_command(&space, &[ShortcutScope::Player], false, &rebound, Other).is_none(),
            "旧键位应失效"
        );
        let shift_p = keystroke("shift-p");
        let matched = match_command(&shift_p, &[ShortcutScope::Player], false, &rebound, Other)
            .expect("new chord");
        assert_eq!(matched.id, "play-toggle");
    }

    #[test]
    fn from_keystroke_maps_primary_modifier_per_platform() {
        let other = KeyChord::from_keystroke(&keystroke("ctrl-shift-m"), Other).expect("chord");
        assert_eq!(other.to_storage_string(), "cmd-shift-m");
        assert_eq!(other.format_for(Other), "Ctrl+Shift+M");

        let mac = KeyChord::from_keystroke(&keystroke("cmd-shift-m"), Mac).expect("chord");
        assert_eq!(mac.to_storage_string(), "cmd-shift-m");
        assert_eq!(mac.format_for(Mac), "Cmd+Shift+M");

        assert!(KeyChord::from_keystroke(&keystroke("shift"), Other).is_none());
    }
}

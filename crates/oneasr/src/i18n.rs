use oneasr_core::ModelId;
use oneasr_core::i18n::{Str, UiLang, ui_lang};

pub use oneasr_core::i18n::t;

/// 快捷键提示里的主修饰键属于平台，不属于界面语言：macOS 写 Cmd+，
/// 其他平台写 Ctrl+。拆成吃平台参数的纯函数，Linux CI 上也能验证两条路径。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ShortcutPlatform {
    Mac,
    Other,
}

impl ShortcutPlatform {
    pub(crate) fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::Mac
        } else {
            Self::Other
        }
    }

    /// 主修饰键前缀。
    pub(crate) fn modifier(self) -> &'static str {
        match self {
            Self::Mac => "Cmd+",
            Self::Other => "Ctrl+",
        }
    }

    /// 展开/收起替换的快捷键：macOS 是 Cmd+Shift+F，其他平台是 Ctrl+H。
    fn replace_key(self) -> &'static str {
        match self {
            Self::Mac => "Cmd+Shift+F",
            Self::Other => "Ctrl+H",
        }
    }
}

/// 把双语文案里的 `{mod}` / `{replace}` 换成当前平台的快捷键拼写。
pub(crate) fn shortcut(text: &str) -> String {
    shortcut_for(ShortcutPlatform::current(), text)
}

pub(crate) fn shortcut_for(platform: ShortcutPlatform, text: &str) -> String {
    text.replace("{mod}", platform.modifier())
        .replace("{replace}", platform.replace_key())
}

#[allow(non_snake_case)]
pub mod L {
    use super::Str;

    pub const NAV_TRANSCRIPT: Str = Str::new("文稿", "Scripts");
    pub const NAV_SUBTITLE_EDIT: Str = Str::new("字幕", "Subtitles");
    pub const NAV_HOTWORDS: Str = Str::new("热词", "Hotwords");
    pub const NAV_SETTINGS: Str = Str::new("设置", "Settings");
    // 左栏导航名（Screen::nav_label）。侧栏展开时顶栏不再复读这一句，
    // 只在收成图标轨时把它放回 #page-title。NAV_* 是更短的名字，留给空态和状态文案。
    pub const SCR_QUEUE: Str = Str::new("语音转录", "Transcription");
    pub const SCR_TRANSCRIPT: Str = Str::new("文稿匹配", "Script matching");
    pub const SCR_SUBTITLE_EDIT: Str = Str::new("字幕编辑", "Subtitle editing");
    pub const SCR_HOTWORDS: Str = Str::new("热词管理", "Hotwords");
    pub const SCR_STATS: Str = Str::new("数据统计", "Statistics");
    pub const SCR_HISTORY: Str = Str::new("历史记录", "History");
    pub const SCR_MODELS: Str = Str::new("模型管理", "Models");
    pub const SCR_SETTINGS: Str = Str::new("偏好设置", "Preferences");
    pub const SIDEBAR_COLLAPSE: Str = Str::new("收起", "Collapse");
    pub const SIDEBAR_EXPAND: Str = Str::new("展开", "Expand");
    pub const OPEN_HOMEPAGE: Str = Str::new("打开主页 · oneasr.app", "Open homepage · oneasr.app");

    pub const TRAY_SHOW: Str = Str::new("显示窗口", "Show window");
    pub const TRAY_QUIT: Str = Str::new("退出", "Quit");

    pub const ENGINE_ASR: Str = Str::new("转写", "ASR");
    pub const ENGINE_SKIPPED: Str = Str::new("不参与", "not used");
    pub const ENGINE_READY: Str = Str::new("就绪", "Ready");
    pub const ENGINE_NO_MODEL: Str = Str::new("模型缺失", "model missing");
    pub const ENGINE_MODEL_PARTIAL: Str = Str::new("模型不完整", "model incomplete");
    pub const ENGINE_NOT_READY: Str = Str::new("未就绪", "not ready");

    pub const SETTINGS_LOAD_FAILED: Str = Str::new(
        "设置读取失败，已用默认值启动；详情见日志",
        "Could not read settings; started with defaults (see the log)",
    );
    pub const HOTWORDS_LOAD_FAILED: Str = Str::new(
        "热词库读取失败，已用可用部分启动；详情见日志",
        "Could not read the hotword library; started with what was readable (see the log)",
    );

    pub const QUEUE_EMPTY: Str = Str::new("还没有任务", "No tasks yet");
    pub const QUEUE_EMPTY_HINT: Str = Str::new(
        "添加音频或视频文件，也可以直接拖进窗口",
        "Add audio or video files, or drop them here",
    );
    pub const QUEUE_START_ALL: Str = Str::new("全部开始", "Start all");
    pub const QUEUE_CLEAR: Str = Str::new("清空", "Clear");
    pub const QUEUE_CLEAR_CONFIRM: Str = Str::new("确认清空", "Confirm clear");
    pub const QUEUE_STOP_ALL: Str = Str::new("全部停止", "Stop all");
    pub const QUEUE_SELECT_ALL: Str = Str::new("全选", "Select all");
    pub const QUEUE_CLEAR_SELECTION: Str = Str::new("取消选择", "Clear selection");
    pub const QUEUE_TOGGLE_SELECT: Str = Str::new("选择或取消选择任务", "Select or deselect task");
    pub const QUEUE_BATCH_START: Str = Str::new("开始", "Start");
    pub const QUEUE_BATCH_STOP: Str = Str::new("停止", "Stop");
    pub const QUEUE_BATCH_LANG: Str = Str::new("语言", "Language");
    pub const QUEUE_BATCH_HOTWORDS: Str = Str::new("热词", "Hotwords");
    pub const QUEUE_MULTI_HINT: Str = Str::new(
        "按住左键滑选 · Ctrl/Cmd 点击增减 · Shift 连选 · Esc 退出",
        "Drag to multi-select · Ctrl/Cmd+click toggle · Shift range · Esc exit",
    );
    pub const QUEUE_MULTI_STATUS_TITLE: Str = Str::new("状态分布", "Status breakdown");
    pub const QUEUE_ADD: Str = Str::new("添加…", "Add…");
    pub const QUEUE_ADD_MEDIA: Str = Str::new("添加音视频…", "Add media…");
    pub const DROP_TO_ADD: Str = Str::new("松开以添加文件", "Drop to add files");
    pub const DROP_TO_ADD_SUBTITLE_EDIT: Str = Str::new(
        "松开以打开字幕或关联音视频",
        "Drop to open subtitles or link media",
    );
    pub const DROP_TO_ADD_TRANSCRIPT: Str =
        Str::new("松开以添加音视频或文稿", "Drop to add media or scripts");
    pub const SETUP_DROP_BLOCKED: Str = Str::new(
        "请先完成初始设置，再添加文件",
        "Finish setup before adding files",
    );
    pub const QUEUE_DROP_FOOTER: Str = Str::new(
        "拖入音视频文件，或点击添加",
        "Drop audio or video files here, or click to add",
    );
    pub const QUEUE_DETAIL_TITLE: Str = Str::new("当前任务", "Current task");
    pub const QUEUE_POSITION: Str = Str::new("队列位置", "Queue position");
    pub const CLOSE: Str = Str::new("关闭", "Close");
    pub const QUEUE_ERROR_TITLE: Str = Str::new("失败原因", "Why it failed");
    pub const QUEUE_ERROR_COPY: Str = Str::new("复制", "Copy");
    pub const QUEUE_ERROR_RETRY: Str = Str::new("重试", "Retry");
    pub const COPY_ERROR: Str = Str::new("复制错误信息", "Copy error");
    pub const ERROR_COPIED: Str = Str::new("错误信息已复制", "Error copied");
    pub const QUEUE_DETAIL_EMPTY: Str = Str::new(
        "选择一项任务查看详情",
        "Select a task to inspect its details",
    );
    pub const QUEUE_BATCH_SUMMARY: Str = Str::new("队列概况", "Queue overview");
    pub const QUEUE_READY_TITLE: Str = Str::new("开始前检查", "Before you start");
    pub const QUEUE_MODEL_STACK: Str = Str::new("模型组合", "Model stack");
    pub const QUEUE_PROGRESS: Str = Str::new("进度", "Progress");
    pub const MODEL_LOADING_HINT: Str = Str::new(
        "正在加载模型，首次加载可能需要一些时间",
        "Loading model; the first load may take a while",
    );
    pub const STAGE_INDETERMINATE_HINT: Str = Str::new(
        "当前阶段进度暂不可精确测量",
        "Progress is not measurable yet in this stage",
    );
    pub const QUEUE_TIME: Str = Str::new("用时", "Time taken");
    pub const QUEUE_HOTWORDS: Str = Str::new("热词组", "Hotword group");
    pub const QUEUE_OUTPUT_FILE: Str = Str::new("输出文件", "Output file");
    pub const QUEUE_PREVIOUS_OUTPUT: Str = Str::new("上次输出", "Previous output");
    pub const QUEUE_OUTPUT: Str = Str::new("输出", "Output");
    pub const TASK_PENDING: Str = Str::new("待处理", "Pending");
    pub const TASK_QUEUED: Str = Str::new("排队中", "Queued");
    pub const TASK_RUNNING: Str = Str::new("进行中", "Running");

    pub const TASK_INTERRUPTED: Str = Str::new("中断", "Interrupted");

    pub const TASK_CONTINUE: Str = Str::new("继续", "Resume");

    pub const TASK_RESUME_CONVERTED: Str = Str::new("已转码", "Converted");
    pub const TASK_DONE: Str = Str::new("完成", "Done");
    pub const TASK_FAILED: Str = Str::new("失败", "Failed");
    pub const TASK_CANCELLED: Str = Str::new("已取消", "Cancelled");
    pub const TASK_PREPARING: Str = Str::new("准备中", "Preparing");

    pub const TASK_STOPPING: Str = Str::new("停止中", "Stopping");
    pub const TASK_START: Str = Str::new("开始转写", "Start");
    pub const TASK_RETRANSCRIBE: Str = Str::new("重新转写", "Retranscribe");
    pub const TASK_STOP: Str = Str::new("停止转写", "Stop");
    pub const TASK_OPEN_DIR: Str = Str::new("打开所在文件夹", "Show in folder");
    pub const TASK_REMOVE: Str = Str::new("删除", "Remove");
    pub const TASK_MORE: Str = Str::new("更多操作", "More actions");

    pub const TASK_LANGUAGE_ALL: Str = Str::new("应用到所有任务", "Apply to all tasks");

    pub const TASK_TIMING: Str = Str::new("耗时明细", "Time breakdown");
    pub const TASK_OPEN_OUTPUT_DIR: Str = Str::new("打开输出所在文件夹", "Show output in folder");
    pub const S_REVEAL_PATH: Str = Str::new("打开所在文件夹", "Show in folder");
    pub const CLEAR_RUNNING_CONFIRM: Str = Str::new(
        "有任务在运行：再点一次「清空」会先停止再清空",
        "A task is running: click Clear again to stop it, then clear",
    );
    pub const QUEUE_LANG: Str = Str::new("识别语言", "Source language");
    pub const UNDO: Str = Str::new("撤销", "Undo");
    pub const UNDONE: Str = Str::new("已撤销", "Undone");
    pub const ROW_REMOVED: Str =
        Str::new("已删除这一行，可以撤销", "Row removed, undo is available");
    pub const SCRIPT_REMOVED_UNDO: Str =
        Str::new("已移除文稿，可以撤销", "Script removed, undo is available");
    pub const HW_CHIP_NONE: Str = Str::new("无热词", "No hotwords");
    // 仅测试用来断言自动转写页菜单里不再出现挂文稿入口。
    #[cfg(test)]
    pub const SCRIPT_ATTACH: Str = Str::new("加文稿", "Add script");

    pub const MATCH_ADD_TASK: Str = Str::new("添加…", "Add…");
    pub const MATCH_ADD_TASK_TIP: Str = Str::new(
        "将同名音视频与文稿（txt/srt/vtt/ass）一起拖入自动配对，也可点击添加选择",
        "Drop same-name media and scripts (txt/srt/vtt/ass) together to auto-pair, or click Add to choose files",
    );
    pub const MATCH_UNPAIRED: Str = Str::new("未挂载文稿", "No script attached");
    pub const TR_UNPAIRED_HINT: Str = Str::new(
        "拖入 .txt / .srt / .vtt / .ass 文稿，或点击下方选择",
        "Drop a .txt / .srt / .vtt / .ass script here, or choose one below.",
    );
    pub const TR_OVER_BUDGET_TIP: Str =
        Str::new("跳到下一行超长字幕", "Jump to the next long line");
    pub const TR_EDITOR_HINTS: Str = Str::new(
        "Enter 断行 · Backspace 合并 · {mod}F 查找 · {mod}S 保存",
        "Enter split · Backspace merge · {mod}F find · {mod}S save",
    );
    pub const TR_EDITOR_ARIA: Str = Str::new("文稿编辑器", "Script editor");
    pub const TR_SRT_COUNT_CHANGED: Str = Str::new(
        "行数已变（打轴将用当前正文）",
        "Line count changed (alignment uses current text)",
    );
    pub const TR_SPLIT: Str = Str::new("智能断句", "Split long lines");
    pub const TR_GUIDE_HANDLE: Str = Str::new(
        "拖动调整智能断句的每行上限",
        "Drag to set the line limit for Smart Break",
    );
    pub const TR_LEN_INPUT: Str = Str::new(
        "输入自定义每行上限，按 Enter 应用",
        "Enter a custom line limit and press Enter",
    );
    pub const TR_SHORT: Str = Str::new("短", "Short");
    pub const TR_STANDARD: Str = Str::new("标准", "Std");
    pub const TR_LOOSE: Str = Str::new("长", "Long");
    pub const TR_POLISH: Str = Str::new("整理文稿…", "Polish script…");
    pub const TR_POLISH_TIP: Str = Str::new(
        "整理文稿：按文本内容整理标点、全半角与间距（不改行）",
        "Polish script: clean up punctuation, width & spacing by text (no line changes)",
    );
    pub const TR_RELOAD: Str = Str::new("重新读取", "Reload");
    pub const TR_RELOAD_TIP: Str = Str::new(
        "重新读取源文件（放弃改动）",
        "Reload from file (discard edits)",
    );
    pub const TR_REMOVE: Str = Str::new("移除文稿", "Remove script");
    pub const TR_EDIT_LINE: Str = Str::new("编辑这一行", "Edit line");
    pub const TR_PICK: Str = Str::new("选择文稿…", "Choose a script…");
    pub const TR_COL_INDEX: Str = Str::new("序号", "No.");
    pub const TR_COL_TEXT: Str = Str::new("正文", "Text");
    pub const TR_COL_CHARS: Str = Str::new("字数", "Chars");
    pub const TR_COL_WORDS: Str = Str::new("词数", "Words");
    pub const TR_NONE_ROW: Str = Str::new("还未挂载文稿", "No script attached");
    pub const TR_NO_TASK_EMPTY_HINT: Str = Str::new(
        "选择一条任务即可编辑文稿",
        "Select a task to edit its script.",
    );
    pub const TR_NO_TASK_TITLE: Str = Str::new("未选择任务", "No task selected");
    pub const SCRIPT_LABEL: Str = Str::new("文稿", "Script");
    pub const TR_SAVE: Str = Str::new("保存文稿", "Save script");
    pub const TR_UNDO_TIP: Str = Str::new("撤销 ({mod}Z)", "Undo ({mod}Z)");
    pub const TR_REDO_TIP: Str = Str::new("重做 ({mod}Shift+Z)", "Redo ({mod}Shift+Z)");
    pub const TR_FIND_TIP: Str = Str::new("查找与替换 ({mod}F)", "Find & replace ({mod}F)");
    pub const TR_SEARCH_PLACEHOLDER: Str = Str::new("查找正文…", "Find in script…");
    pub const TR_REPLACE_PLACEHOLDER: Str = Str::new("替换为…", "Replace with…");
    pub const TR_CASE_SENSITIVE: Str = Str::new("区分大小写", "Match case");
    pub const TR_SEARCH_PREV: Str =
        Str::new("上一处 (Shift+Enter)", "Previous match (Shift+Enter)");
    pub const TR_SEARCH_NEXT: Str = Str::new("下一处 (Enter)", "Next match (Enter)");
    pub const TR_SEARCH_CLOSE: Str = Str::new("关闭 (Esc)", "Close (Esc)");
    pub const TR_SEARCH_NO_MATCH: Str = Str::new("无匹配", "No match");
    pub const TR_REPLACE_TOGGLE_TIP: Str =
        Str::new("展开/收起替换 ({replace})", "Toggle replace ({replace})");
    pub const TR_REPLACE_ONE: Str = Str::new("替换当前", "Replace current");
    pub const TR_REPLACE_ALL: Str = Str::new("全部替换", "Replace all");
    pub const TR_UNSAVED: Str = Str::new("未保存", "Unsaved");
    pub const TR_REREAD_TITLE: Str = Str::new("放弃未保存的修改？", "Discard unsaved changes?");
    pub const TR_REREAD_DESC: Str = Str::new(
        "重新读取会丢掉这次编辑，回到文件里的内容。",
        "Re-reading will discard your edits and reload the file.",
    );
    pub const TR_REREAD_OK: Str = Str::new("放弃并重读", "Discard and re-read");
    pub const TR_SAVE_TIP: Str = Str::new(
        "保存到源文件（SRT 保留时间码）",
        "Save to file (keeps SRT timings)",
    );
    pub const SOURCE_MISSING: Str = Str::new("源文件缺失", "Source file missing");
    pub const SOURCE_INACCESSIBLE: Str = Str::new("无法访问源文件", "Source file inaccessible");
    pub const SOURCE_RECHECK: Str = Str::new("重新检查", "Recheck");
    pub const TR_SAVED: Str = Str::new("文稿已保存", "Script saved");
    pub const TR_SAVE_NO_PATH: Str = Str::new(
        "这份文稿没有源文件，没法保存回去",
        "This script has no source file to save back to",
    );
    pub const TR_EDIT_LOCKED: Str = Str::new(
        "排队 / 运行中的文稿不能改",
        "A queued or running script is locked",
    );
    pub const TR_BAD_SRT: Str = Str::new(
        "这份 SRT 里找不到时间码，没法安全回写",
        "No timecodes found in this SRT; refusing to write it back",
    );
    pub const MATCH_ATTACH: Str = Str::new("挂载文稿", "Attach script");
    pub const MATCH_REPLACE: Str = Str::new("更换文稿", "Replace script");
    pub const MATCH_EMPTY: Str = Str::new("还没有配对任务", "No matched tasks yet");
    pub const WHY_NO_MATCHED: Str = Str::new(
        "先在文稿匹配添加配对任务",
        "Add a matched task on the Script matching page first",
    );
    pub const QUEUE_EMPTY_AUTO_ONLY: Str = Str::new("没有自动转写任务", "No auto-transcribe tasks");
    pub const QUEUE_EMPTY_AUTO_ONLY_HINT: Str = Str::new(
        "队列里的任务都挂了文稿，去文稿匹配处理",
        "Every task here has a script; see the Script matching page",
    );
    pub const TR_REPLACE_TITLE: Str = Str::new(
        "更换文稿会丢掉未保存的修改？",
        "Replace script and discard unsaved changes?",
    );
    pub const TR_REPLACE_DESC: Str = Str::new(
        "更换后会读入新文件，这次编辑的改动不会保留。",
        "The new file will be read in; edits made here will not be kept.",
    );
    pub const TR_REPLACE_OK: Str = Str::new("更换文稿", "Replace script");
    pub const SE_CLOSE_SUBTITLE: Str = Str::new("关闭字幕", "Close subtitle");
    pub const SE_CLOSE_DESC: Str = Str::new(
        "关闭会丢掉这份字幕的未保存修改，并解除已关联的音视频。",
        "Closing discards unsaved changes to this subtitle and unlinks the linked media.",
    );
    pub const SE_CLOSE_OK: Str = Str::new("放弃并关闭", "Discard and close");
    pub const SE_UNLINK_VIDEO: Str = Str::new("取消关联音视频", "Unlink media");
    pub const SE_DROP_UNSUPPORTED: Str = Str::new(
        "已忽略不支持的文件；字幕编辑只接收 SRT / VTT / ASS / LRC 与音视频",
        "Ignored unsupported files; the subtitle editor accepts SRT / VTT / ASS / LRC and media",
    );
    pub const SE_SAVE_AS_TIP: Str = Str::new("保存会打开另存为", "Save opens Save as");
    pub const SE_SAVE_AS_ASS_TIP: Str = Str::new(
        "样式尚未保存，保存会打开另存为（ASS）",
        "Style isn't saved yet; Save opens Save as (ASS)",
    );
    pub const SE_IMPORT_SUBTITLES: Str = Str::new("导入字幕…", "Import subtitles…");
    pub const SE_FORMAT_HINT: Str = Str::new(
        "可拖入 SRT、VTT、ASS 或 LRC 字幕",
        "Drop an SRT, VTT, ASS, or LRC file here",
    );
    pub const SE_IMPORT_HINT: Str = Str::new(
        "支持 SRT、VTT、LRC 与 ASS 卡拉OK（保留逐字时间）；ASS 其它复杂特效不保留",
        "Supports SRT, VTT, LRC, and ASS karaoke (word timing kept); other ASS effects are not kept",
    );
    pub const SE_SAVE_AS: Str = Str::new("另存为…", "Save as…");
    pub const SE_EXPORT: Str = Str::new("导出", "Export");
    pub const SE_EXPORT_SRT: Str = Str::new("导出 SRT…", "Export SRT…");
    pub const SE_EXPORT_VTT: Str = Str::new("导出 VTT…", "Export VTT…");
    pub const SE_EXPORT_ASS: Str = Str::new("导出 ASS 样式副本…", "Export ASS style copy…");
    pub const SE_EXPORT_ASS_TIP: Str = Str::new(
        "导出当前样式的字幕副本（不保存当前文档）",
        "Exports a subtitle copy in the current style (does not save the current document)",
    );
    pub const SE_EXPORT_LRC: Str = Str::new("导出 LRC…", "Export LRC…");
    pub const SE_ADD_CUE: Str = Str::new("添加条目", "Add cue");
    pub const SE_DELETE_CUE: Str = Str::new("删除条目", "Delete cue");
    pub const SE_ALIGN_START: Str = Str::new("起点对齐播放头", "Align start to playhead");
    pub const SE_ALIGN_END: Str = Str::new("终点对齐播放头", "Align end to playhead");
    pub const SE_PLAYBACK_SPEED: Str = Str::new("播放倍速", "Playback speed");
    pub const SE_PREV_FRAME: Str = Str::new("上一帧", "Previous frame");
    pub const SE_NEXT_FRAME: Str = Str::new("下一帧", "Next frame");
    pub const SE_MUTE: Str = Str::new("静音", "Mute");
    pub const SE_UNMUTE: Str = Str::new("取消静音", "Unmute");
    pub const SE_FULLSCREEN: Str = Str::new("全屏预览", "Fullscreen preview");
    pub const SE_EXIT_FULLSCREEN: Str = Str::new("退出全屏 (Esc)", "Exit fullscreen (Esc)");
    pub const SE_FS_PIN_HUD: Str = Str::new("固定控制栏", "Pin controls");
    pub const SE_FS_UNPIN_HUD: Str = Str::new("取消固定控制栏", "Unpin controls");
    pub const SE_FS_PROGRESS: Str = Str::new("拖动调整播放进度", "Drag to seek playback position");
    pub const SE_LOOP_CUE: Str = Str::new("单条循环试听", "Loop selected cue");
    pub const SE_SPLIT_CUE: Str = Str::new("分割", "Split");
    pub const SE_SPLIT_AUTO: Str = Str::new(
        "在靠近中间的自然断点分割",
        "Split at a natural break near the middle",
    );
    pub const SE_NO_SPLIT_POINT: Str = Str::new(
        "没有可用的分割位置，请检查正文和时间范围",
        "No split point available. Check the text and duration.",
    );
    pub const SE_MERGE_CUE: Str = Str::new("合并下一条", "Merge with next");
    pub const SE_REDO: Str = Str::new("重做", "Redo");
    pub const SE_REGENERATE: Str = Str::new("重新生成", "Regenerate");
    pub const SE_REGENERATE_TIP: Str = Str::new(
        "用原始时间轴重新生成条目（替换当前编辑，可撤销）",
        "Regenerate cues from the original timeline (replaces edits; undoable)",
    );
    pub const SE_NO_TIMELINE_TIP: Str = Str::new(
        "这份字幕没有原始时间轴，没法重新生成",
        "This subtitle has no original timeline to regenerate from",
    );
    pub const SE_NO_SOURCE_TIP: Str = Str::new(
        "这份字幕没有可回写的文件，请用「另存为」",
        "No file to save back to; use Save as",
    );
    pub const SE_SRT_SAVE_AS_ONLY: Str = Str::new(
        "已打开，但原 SRT 不能原地保存，请用「另存为」",
        "Opened, but the original SRT can't be saved in place — use Save as",
    );
    pub const SE_STYLE_NOT_SAVED_SAVE_AS_ASS: Str = Str::new(
        "样式还没保存，写入当前格式会丢失样式，请用「另存为」保存为 ASS",
        "The style isn't saved yet and this format would drop it — use Save as to save an ASS file",
    );
    pub const SE_STYLE_NOT_SAVED_AFTER_SAVE_AS: Str = Str::new(
        "字幕已另存，但样式未保存（SRT/VTT/LRC 不写样式），请另存为 ASS 保存样式",
        "Subtitles saved as a copy, but the style wasn't saved (SRT/VTT/LRC don't store styles) — Save as ASS to keep it",
    );
    pub const SE_COL_START: Str = Str::new("开始", "Start");
    pub const SE_COL_END: Str = Str::new("结束", "End");
    pub const SE_COL_TIME: Str = Str::new("时间", "Time");
    pub const SE_EDIT_TIME_HINT: Str = Str::new(
        "Enter 确认 · Tab 切换字段 · Esc 取消",
        "Enter apply · Tab next field · Esc cancel",
    );
    pub const SE_EDIT_TIP: Str = Str::new(
        "双击或按 Enter 编辑（Esc 取消）",
        "Double-click or press Enter to edit (Esc cancels)",
    );
    pub const SE_BAD_TIME: Str = Str::new("时间格式不对", "Invalid time format");
    pub const SE_TIME_ORDER: Str = Str::new(
        "结束时间不能早于开始时间",
        "End time cannot be before start time",
    );
    pub const SE_SAVED: Str = Str::new("字幕已保存", "Subtitles saved");
    pub const SE_OPEN_FAILED: Str = Str::new("字幕打开失败", "Could not open subtitles");
    pub const SE_DISCARD_TITLE: Str = Str::new(
        "放弃未保存的字幕修改？",
        "Discard unsaved subtitle changes?",
    );
    pub const SE_DISCARD_DESC: Str = Str::new(
        "打开另一份字幕会丢掉这次编辑。",
        "Opening another subtitle will discard these edits.",
    );
    pub const SE_DISCARD_OK: Str = Str::new("放弃并打开", "Discard and open");
    pub const SE_REGEN_TITLE: Str = Str::new(
        "重新生成会替换当前编辑？",
        "Regenerate and replace current edits?",
    );
    pub const SE_REGEN_DESC: Str = Str::new(
        "条目将按原始时间轴重新生成；这次编辑可以撤销回来。",
        "Cues will be regenerated from the original timeline; these edits can be brought back with Undo.",
    );
    pub const SE_FROM_FILE: Str = Str::new("外部文件", "External file");
    pub const SE_FROM_TASK: Str = Str::new("完成任务", "Finished task");
    pub const SE_FROM_HISTORY: Str = Str::new("历史结果", "History");
    pub const SE_NO_CUE: Str = Str::new("选中一条字幕再操作", "Select a cue first");
    pub const SE_CUE_DELETED: Str =
        Str::new("已删除这一条，可以撤销", "Cue deleted; undo is available");
    pub const SE_COPY_TEXT: Str = Str::new("复制正文", "Copy text");
    pub const SE_DELETE_SELECTED: Str = Str::new("删除所选", "Delete selected");
    pub const SE_MERGE_SELECTED: Str = Str::new("合并所选", "Merge selected");
    pub const SE_MERGE_CONTIGUOUS: Str =
        Str::new("合并只支持连续的选区", "Merge needs a contiguous selection");
    pub const SE_SELECTION_ACTIONS: Str = Str::new("选区操作", "Selection actions");
    pub const SE_SELECT_ALL: Str = Str::new("全选", "Select all");
    pub const SE_COLLAPSE_SELECTION: Str = Str::new("退出多选", "Clear multi-selection");
    pub const SE_SHIFT_EARLIER: Str = Str::new("提前 100 ms", "Shift earlier 100 ms");
    pub const SE_SHIFT_LATER: Str = Str::new("延后 100 ms", "Shift later 100 ms");
    pub const SE_ADJUST_TIME: Str = Str::new("调整时间…", "Adjust time…");
    pub const SE_TOOLS: Str = Str::new("更多工具", "Tools");
    pub const SE_OFFSET_TITLE: Str = Str::new("批量时间偏移", "Shift selected timing");
    pub const SE_OFFSET_HINT: Str = Str::new(
        "输入毫秒偏移，正数延后、负数提前",
        "Offset in milliseconds; positive later, negative earlier",
    );
    pub const SE_OFFSET_PLACEHOLDER: Str = Str::new("例如 -200", "e.g. -200");
    pub const SE_OFFSET_APPLY: Str = Str::new("应用偏移", "Apply offset");
    pub const SE_OFFSET_BAD: Str = Str::new(
        "偏移必须是整数毫秒",
        "Offset must be a whole number of milliseconds",
    );
    pub const SE_OFFSET_APPLIED: Str = Str::new("已偏移所选条目", "Shifted selected cues");
    pub const SE_OFFSET_BLOCKED: Str = Str::new(
        "已按边界钳制，避免负时间或重叠",
        "Clamped to avoid negative times or overlap",
    );
    pub const SE_FIND_TIP: Str = Str::new("查找 ({mod}F)", "Find ({mod}F)");
    pub const SE_FIND_PLACEHOLDER: Str = Str::new("查找字幕正文", "Find in subtitles");
    pub const SE_REPLACE_PLACEHOLDER: Str = Str::new("替换为", "Replace with");
    pub const SE_FIND_PREV: Str = Str::new("上一处", "Previous match");
    pub const SE_FIND_NEXT: Str = Str::new("下一处", "Next match");
    pub const SE_FIND_CLOSE: Str = Str::new("关闭查找", "Close find");
    pub const SE_FIND_SELECTION_ONLY: Str = Str::new("仅选区", "Selection only");
    pub const SE_FIND_NO_MATCH: Str = Str::new("无匹配", "No matches");
    pub const SE_FIND_REPLACE_TOGGLE: Str = Str::new("替换", "Replace");
    pub const SE_FIND_REPLACE_ONE: Str = Str::new("替换当前", "Replace current");
    pub const SE_FIND_REPLACE_ALL: Str = Str::new("全部替换", "Replace all");
    pub const SE_SPLIT_SINGLE_ONLY: Str = Str::new(
        "分割只支持单条字幕，请先选中一条",
        "Split works on one cue; select a single cue first",
    );
    pub const SE_RANGE_NEEDS_CONTIGUOUS: Str = Str::new(
        "范围播放/循环需要连续选区",
        "Range play and loop need a contiguous selection",
    );
    pub const SE_SPLIT_AT_CURSOR: Str = Str::new("在光标处分割", "Split at cursor");
    pub const SE_CONTINUE_EDIT_FIRST: Str = Str::new(
        "已是第一条，没有上一条可继续校对",
        "First cue: no previous cue to continue editing",
    );
    pub const SE_CONTINUE_EDIT_LAST: Str = Str::new(
        "已是最后一条，没有下一条可继续校对",
        "Last cue: no next cue to continue editing",
    );
    pub const SE_SPLIT_AT_CURSOR_TIP: Str = Str::new(
        "按正文光标分割当前编辑条目",
        "Split the editing cue at the text cursor",
    );
    pub const SE_SELECT_TO_START: Str = Str::new("选至开头", "Select to start");
    pub const SE_SELECT_TO_END: Str = Str::new("选至末尾", "Select to end");
    pub const SE_PLAY_SELECTION: Str = Str::new("播放所选", "Play selection");
    pub const SE_LOCAL_SMART: Str = Str::new("智能断句", "Smart segment");
    pub const SE_LOCAL_RUNNING: Str = Str::new("正在处理所选条目…", "Processing selected cues…");
    pub const SE_LOCAL_NO_SELECTION: Str = Str::new(
        "请先选中连续的字幕条目",
        "Select one or more contiguous cues first",
    );
    #[cfg(test)]
    pub const SE_LOCAL_NO_MEDIA: Str = Str::new(
        "没有可用的音视频，先关联媒体或从任务/历史打开",
        "No media available; link media or open from a task or history entry",
    );
    pub const SE_LOCAL_FAILED: Str = Str::new("局部处理失败", "Local action failed");
    pub const SE_LOCAL_STALE: Str = Str::new(
        "字幕或选区已变化，结果已丢弃",
        "Subtitles or selection changed; the result was discarded",
    );
    pub const SE_LOCAL_APPLIED: Str =
        Str::new("已应用修改，可撤销", "Changes applied. You can undo them.");
    pub const SE_LOCAL_PREVIEW: Str = Str::new("审阅改动", "Review changes");
    pub const SE_LOCAL_BEFORE: Str = Str::new("原字幕", "Original");
    pub const SE_LOCAL_AFTER: Str = Str::new("建议结果", "Suggested");
    pub const SE_LOCAL_APPLY: Str = Str::new("应用全部", "Apply all");
    pub const SE_LOCAL_UNCHANGED: Str = Str::new("断句没有变化", "No segmentation changes");
    pub const SE_REVIEW_PREV: Str = Str::new("上一处改动", "Previous change");
    pub const SE_REVIEW_NEXT: Str = Str::new("下一处改动", "Next change");
    pub const SE_REVIEW_MERGE: Str = Str::new("合并字幕", "Merge cues");
    pub const SE_REVIEW_SPLIT: Str = Str::new("分割字幕", "Split cues");
    pub const SE_REVIEW_ADJUST: Str = Str::new("调整断句", "Adjust breaks");
    pub const SE_REVIEW_TIMING_WARNING: Str = Str::new(
        "应用后，部分改动的字幕将失去逐词高亮。",
        "Some changed cues will lose word highlighting if applied.",
    );
    pub const SE_REVIEW_TIME: Str = Str::new("调整时间", "Adjust timing");
    pub const SE_ISSUE_PREV: Str = Str::new("上一条问题字幕", "Previous flagged cue");
    pub const SE_ISSUE_NEXT: Str = Str::new("下一条问题字幕", "Next flagged cue");
    pub const SE_LOCAL_CANCEL: Str = Str::new("取消", "Cancel");
    pub const SE_QUALITY_TOGGLE: Str = Str::new("质量检查", "Quality check");
    pub const SE_QUALITY_TITLE: Str = Str::new("字幕质量检查", "Subtitle quality");
    pub const SE_QUALITY_CLEAN: Str = Str::new("全部通过", "All clear");
    pub const SE_QUALITY_EMPTY_TEXT: Str = Str::new("空正文", "Empty text");
    pub const SE_QUALITY_TIME_ORDER: Str = Str::new("时间倒序", "Time reversed");
    pub const SE_QUALITY_TOO_SHORT: Str = Str::new("时长过短", "Too short");
    pub const SE_QUALITY_OVERLAP: Str = Str::new("时间重叠", "Overlap");
    pub const SE_QUALITY_TOO_LONG: Str = Str::new("单行过长", "Too long");
    pub const SE_QUALITY_FAST_READING: Str = Str::new("阅读速度过快", "Reading too fast");
    pub const SE_EXPORT_SELECTED_SRT: Str = Str::new("导出所选 SRT…", "Export selected SRT…");
    pub const SE_EXPORT_SELECTED_VTT: Str = Str::new("导出所选 VTT…", "Export selected VTT…");
    pub const SE_EXPORT_SELECTED_ASS: Str = Str::new("导出所选 ASS…", "Export selected ASS…");
    pub const SE_EXPORT_SELECTED_LRC: Str = Str::new("导出所选 LRC…", "Export selected LRC…");
    #[cfg(test)]
    pub const SE_STYLE_LOCAL_CLEARED: Str = Str::new(
        "已清除所选条目的局部样式",
        "Cleared local style on selected cues",
    );
    pub const SE_STYLE_NOT_IN_FORMAT: Str = Str::new(
        "当前格式不保存样式，导出 ASS 才保留局部样式",
        "This format does not store styles; export ASS to keep local styles",
    );
    pub const SE_STYLE_TOGGLE: Str = Str::new("样式与导出", "Style & export");
    pub const SE_COLLAPSE_INSPECTOR: Str = Str::new("收起检查器", "Collapse inspector");
    pub const SE_TRANSPORT_MORE: Str = Str::new("更多播控", "Playback options");
    pub const SE_STYLE_TITLE: Str = Str::new("字幕样式", "Subtitle style");
    pub const SE_APPEARANCE: Str = Str::new("外观与效果", "Appearance");
    pub const SE_LAYOUT: Str = Str::new("位置与边距", "Position");
    pub const SE_PRESET_STREAMING: Str = Str::new("流媒体", "Streaming");
    pub const SE_PRESET_ONLINE: Str = Str::new("在线视频", "Online video");
    pub const SE_PRESET_TALKING: Str = Str::new("口播强调", "Talking head");
    pub const SE_PRESET_COURSE: Str = Str::new("课程教学", "Course");
    pub const SE_PRESET_NEWS: Str = Str::new("新闻资讯", "News");
    pub const SE_PRESET_VLOG: Str = Str::new("极简 Vlog", "Vlog");
    pub const SE_PRESET_KARAOKE: Str = Str::new("卡拉 OK", "Karaoke");
    pub const SCENE_DEFAULT: Str = Str::new("默认样式", "Default");
    pub const SCENE_CHANGED: Str = Str::new("已修改", "Modified");
    pub const SCENE_MORE: Str = Str::new("更多预设", "More presets");
    pub const SCENE_LESS: Str = Str::new("收起", "Collapse");
    pub const SCENE_ALL: Str = Str::new("全部", "All");
    pub const SCENE_MINE: Str = Str::new("收藏与自定义", "Favorites & custom");
    pub const SCENE_ADD: Str = Str::new("收藏预设", "Favorite preset");
    pub const SCENE_REMOVE: Str = Str::new("取消收藏", "Remove favorite");
    pub const SCENE_SAMPLE: Str = Str::new("看见星空", "Starry sky");
    pub const SE_PRESET_CINEMA: Str = Str::new("院线电影", "Cinema");
    pub const SE_PRESET_VARIETY: Str = Str::new("综艺娱乐", "Variety");
    pub const SE_PRESET_NEON: Str = Str::new("霓虹青光", "Neon cyan");
    pub const SE_PRESET_DOC: Str = Str::new("纪录片", "Documentary");
    pub const SE_PRESET_VERTICAL: Str = Str::new("短视频", "Short video");
    pub const SE_USER_PRESETS: Str = Str::new("自定义预设", "Custom presets");
    pub const SE_PRESET_SAVE: Str = Str::new("存为预设", "Save preset");
    pub const SE_PRESET_NAME_PH: Str = Str::new("输入预设名称", "Preset name");
    pub const SE_PRESET_NAME_EMPTY: Str = Str::new("请先输入预设名称", "Enter a preset name first");
    pub const SE_PRESET_LIMIT: Str =
        Str::new("自定义预设数量已达上限", "Custom preset limit reached");
    pub const SE_PRESET_SAVED: Str = Str::new("自定义预设已保存", "Custom preset saved");
    pub const SE_PRESET_SAVE_FAILED: Str =
        Str::new("保存自定义预设失败", "Could not save custom preset");
    pub const SE_PRESET_RENAME: Str = Str::new("重命名预设", "Rename preset");
    pub const SE_PRESET_DELETE: Str = Str::new("删除预设", "Delete preset");
    pub const SE_PRESET_DELETE_BODY: Str = Str::new(
        "会从自定义预设里去掉，不能撤销。",
        "Removed from custom presets. This cannot be undone.",
    );
    pub const SE_PRESET_DELETE_OK: Str = Str::new("删除", "Delete");
    pub const SE_PRESET_RENAME_OK: Str = Str::new("确认重命名", "Confirm rename");
    pub const SE_PRESET_RENAME_CANCEL: Str = Str::new("取消重命名", "Cancel rename");
    pub const SE_PRESET_CLASSIC: Str = Str::new("经典通用", "Classic");
    pub const SE_PRESET_BOX: Str = Str::new("黑底圆角", "Rounded box");
    pub const SE_PRESET_GOLD: Str = Str::new("金字黑底", "Gold on dark");
    pub const SE_PRESET_LARGE: Str = Str::new("大字", "Large text");
    pub const SE_PRESET_TOP: Str = Str::new("顶部字幕", "Top subtitle");
    pub const SE_FONT: Str = Str::new("字体", "Font");
    pub const SE_FONT_HINT: Str = Str::new(
        "输入关键词后展开筛选，回车应用字体名。内置字体可商用（SIL OFL 1.1）。",
        "Type to filter the list. Enter applies the name. Built-in fonts allow commercial use (SIL OFL 1.1).",
    );
    pub const SE_FONT_OPEN_DIR: Str = Str::new("打开字体目录", "Open fonts folder");
    pub const SE_FONT_REFRESH: Str = Str::new("刷新", "Refresh");
    pub const SE_FONT_GROUP_BUILTIN: Str = Str::new("内置字体", "Built-in fonts");
    pub const SE_FONT_GROUP_CUSTOM: Str = Str::new("自定义字体", "Custom fonts");
    pub const SE_FONT_GROUP_SYSTEM: Str = Str::new("系统字体", "System fonts");
    pub const SE_FONT_NONE: Str = Str::new("没有匹配的字体", "No matching fonts");
    pub const SE_FONT_DIR_FAILED: Str =
        Str::new("无法创建字体目录", "Could not create the fonts folder");
    pub const SE_FONT_SIZE: Str = Str::new("字号", "Font size");
    pub const SE_TEXT_COLOR: Str = Str::new("文字颜色", "Text color");
    pub const SE_OUTLINE_COLOR: Str = Str::new("描边颜色", "Outline color");
    pub const SE_OUTLINE_WIDTH: Str = Str::new("描边粗细", "Outline width");
    pub const SE_SHADOW: Str = Str::new("阴影", "Shadow");
    pub const SE_BOLD: Str = Str::new("粗体", "Bold");
    pub const SE_UNDERLINE: Str = Str::new("下划线", "Underline");
    pub const SE_SHADOW_COLOR: Str = Str::new("阴影颜色", "Shadow color");
    pub const SE_MARGIN_H: Str = Str::new("水平边距", "Horizontal margin");
    pub const SE_MARGIN_V: Str = Str::new("垂直边距", "Vertical margin");
    pub const SE_STYLE_RESET: Str = Str::new("恢复默认", "Reset");
    pub const SE_ITALIC: Str = Str::new("斜体", "Italic");
    pub const SE_BG_ENABLE: Str = Str::new("字幕背景", "Subtitle background");
    pub const SE_BG_COLOR: Str = Str::new("背景颜色", "Background color");
    pub const SE_BG_OPACITY: Str = Str::new("背景不透明度", "Background opacity");
    pub const SE_PAD_X: Str = Str::new("左右内边距", "Horizontal padding");
    pub const SE_PAD_Y: Str = Str::new("上下内边距", "Vertical padding");
    pub const SE_KARAOKE_ENABLE: Str = Str::new("逐字高亮（卡拉OK）", "Word highlight (karaoke)");
    pub const SE_KARAOKE_COLOR: Str = Str::new("高亮颜色", "Highlight color");
    pub const SE_KARAOKE_NEEDS_TIMESTAMPS: Str = Str::new(
        "仅本机转录或文稿打轴生成的带逐字时间戳字幕可用",
        "Only available for subtitles with word timestamps from local transcription or alignment",
    );
    pub const SE_RADIUS: Str = Str::new("圆角", "Corner radius");
    pub const SE_ALIGN: Str = Str::new("对齐", "Alignment");
    pub const SE_ALIGN_TOP_LEFT: Str = Str::new("左上", "Top left");
    pub const SE_ALIGN_TOP: Str = Str::new("上中", "Top");
    pub const SE_ALIGN_TOP_RIGHT: Str = Str::new("右上", "Top right");
    pub const SE_ALIGN_LEFT: Str = Str::new("左中", "Left");
    pub const SE_ALIGN_CENTER: Str = Str::new("正中", "Center");
    pub const SE_ALIGN_RIGHT: Str = Str::new("右中", "Right");
    pub const SE_ALIGN_BOTTOM_LEFT: Str = Str::new("左下", "Bottom left");
    pub const SE_ALIGN_BOTTOM: Str = Str::new("下中", "Bottom");
    pub const SE_ALIGN_BOTTOM_RIGHT: Str = Str::new("右下", "Bottom right");
    pub const SE_SAMPLE: Str = Str::new("样例文字", "Sample text");
    pub const SE_AUDIO_TRACK: Str = Str::new("音频", "Audio");
    pub const SE_WAVE_LOADING: Str = Str::new("正在分析音频…", "Analyzing audio…");
    pub const SE_WAVE_MISSING: Str = Str::new("音频不可用", "Audio unavailable");
    pub const SE_ZOOM_IN: Str = Str::new("放大时间轴", "Zoom in");
    pub const SE_ZOOM_OUT: Str = Str::new("缩小时间轴", "Zoom out");
    pub const SE_ZOOM_IN_TIP: Str = Str::new(
        "放大时间轴（{mod}滚轮上 / 中键上拖）",
        "Zoom in ({mod}Scroll Up / middle-drag up)",
    );
    pub const SE_ZOOM_OUT_TIP: Str = Str::new(
        "缩小时间轴（{mod}滚轮下 / 中键下拖）",
        "Zoom out ({mod}Scroll Down / middle-drag down)",
    );
    pub const SE_SPEED_TIP: Str =
        Str::new("播放倍速（滚轮调整）", "Playback speed (scroll to adjust)");
    pub const SE_FOLLOW_PLAYHEAD: Str = Str::new("跟随播放头", "Follow playhead");
    pub const SE_SNAP_TOGGLE: Str = Str::new(
        "磁吸对齐（按住 Alt 临时关闭）",
        "Magnetic snap (hold Alt to bypass)",
    );
    pub const SE_TIMELINE_PAN: Str = Str::new("拖动平移时间轴", "Drag to pan timeline");
    pub const SE_WAVE_RESIZE: Str = Str::new(
        "拖动调整波形高度，双击恢复默认",
        "Drag to resize waveform height, double-click to reset",
    );
    pub const SE_PREVIEW_TITLE: Str = Str::new("预览", "Preview");
    pub const SE_VIDEO_PICK: Str = Str::new("关联音视频…", "Link media…");
    pub const SE_VIDEO_HINT: Str = Str::new(
        "关联音视频，跟随播放校对字幕",
        "Link media to review subtitles during playback",
    );
    pub const SE_PLAY: Str = Str::new("播放", "Play");
    pub const SE_PAUSE: Str = Str::new("暂停", "Pause");
    pub const SE_PREV_CUE: Str = Str::new("上一条", "Previous cue");
    pub const SE_NEXT_CUE: Str = Str::new("下一条", "Next cue");
    pub const SE_SEEK_BACK: Str = Str::new("后退 5 秒", "Back 5 seconds");
    pub const SE_SEEK_FWD: Str = Str::new("前进 5 秒", "Forward 5 seconds");
    pub const SE_FRAME_LOADING: Str = Str::new("正在载入当前帧…", "Loading current frame…");
    pub const SE_FRAME_FAILED: Str = Str::new("当前帧载入失败", "Could not load the frame");
    pub const SE_FFMPEG_CHECKING: Str =
        Str::new("正在检查视频导出环境…", "Checking video export support…");
    pub const SE_FFMPEG_MISSING: Str = Str::new(
        "当前环境暂不支持导出字幕视频",
        "Video export is not available on this device",
    );
    pub const SE_FFMPEG_NO_ASS: Str = Str::new(
        "当前视频组件不支持字幕画面合成，无法导出字幕视频",
        "The video component cannot render subtitles into video",
    );
    pub const SE_FFMPEG_NO_X264: Str = Str::new(
        "当前视频组件不支持导出视频",
        "The video component cannot export video",
    );
    pub const SE_FFMPEG_READY: Str = Str::new("可以导出视频", "Ready to export video");
    pub const SE_BURN: Str = Str::new("导出字幕视频…", "Export subtitled video…");
    pub const SE_BURN_DIRTY_TIP: Str = Str::new(
        "使用当前字幕和样式导出，不会保存字幕文件",
        "Exports using the current subtitles and style; does not save the subtitle file",
    );
    pub const SE_BURN_RUNNING: Str = Str::new("正在导出视频", "Exporting video");
    pub const SE_BURN_RETRYING_CPU: Str = Str::new(
        "硬件加速暂不可用，正在改用 CPU 重新导出",
        "Hardware acceleration unavailable; retrying on CPU",
    );
    pub const SE_BURN_SAVING: Str = Str::new("正在保存视频", "Saving video");
    pub const SE_BURN_MODE_HW: Str = Str::new("硬件加速", "Hardware accelerated");
    pub const SE_BURN_MODE_CPU: Str = Str::new("CPU", "CPU");
    pub const SE_BURN_CANCEL: Str = Str::new("取消导出", "Cancel export");
    pub const SE_BURN_DONE: Str = Str::new("字幕视频已导出", "Subtitled video exported");
    pub const SE_BURN_CANCELLED: Str = Str::new("已取消导出", "Export cancelled");
    pub const SE_BURN_FAILED: Str = Str::new("导出失败，请重试。", "Export failed. Try again.");
    pub const SE_BURN_BAD_EXT: Str = Str::new("输出必须是 MP4 文件", "Output must be an MP4 file");
    pub const SE_BURN_IS_SOURCE: Str = Str::new(
        "输出不能覆盖原视频，请换一个新文件名",
        "Output cannot overwrite the source video; pick a new name",
    );
    pub const SE_BURN_NO_DIR: Str = Str::new("输出目录不存在", "Output folder does not exist");
    pub const SE_BURN_NO_VIDEO: Str = Str::new("先关联一个视频再导出", "Link a video first");
    pub const SE_BURN_NO_CUES: Str = Str::new("字幕还没有可用的条目", "No cues to export yet");
    pub const SE_EXPORT_STYLED: Str = Str::new("导出 ASS 样式副本…", "Export ASS style copy…");
    pub const SE_OPEN_FONTS: Str = Str::new("浏览全部字体", "Browse all fonts");
    pub const SE_PREVIEW_BRIGHT: Str = Str::new("亮场", "Bright");
    pub const SE_PREVIEW_DARK: Str = Str::new("暗场", "Dark");
    pub const SE_PREVIEW_OUTDOOR: Str = Str::new("混光", "Mixed");
    pub const SE_FONT_DOWNLOAD_TIP: Str = Str::new("下载此字体", "Download this font");
    pub const SE_FONT_READY_TIP: Str = Str::new("已就绪", "Ready");
    pub const SE_FONT_CANCEL_TIP: Str = Str::new("取消下载", "Cancel download");

    pub const HISTORY_CLEAR: Str = Str::new("清空选择", "Clear selection");
    pub const HISTORY_BATCH_DELETE: Str = Str::new("删除所选", "Delete selected");
    pub const HISTORY_BATCH_EXPORT: Str = Str::new("导出所选…", "Export selected…");
    pub const HISTORY_EXPORT_MORE: Str = Str::new("导出…", "Export…");
    pub const HISTORY_DURATION: Str = Str::new("媒体总时长", "Total duration");
    pub const HISTORY_VISIBLE: Str = Str::new("可见记录", "Visible records");
    pub const HISTORY_SOURCE: Str = Str::new("源文件", "Source file");
    pub const HISTORY_STAGES: Str = Str::new("耗时与阶段", "Processing time and stages");
    pub const HISTORY_REGEN: Str = Str::new(
        "可从时间轴重新生成所有格式",
        "All formats can be regenerated from the timeline",
    );
    pub const HISTORY_COMMON: Str = Str::new("共同可用格式", "Common formats");
    pub const HISTORY_FORMATS: Str = Str::new("可用格式", "Available formats");
    pub const HISTORY_PARAMS: Str = Str::new("字幕参数", "Subtitle settings");
    pub const HISTORY_COPY_FAILED: Str =
        Str::new("无法读取字幕文本", "Could not read subtitle text");
    pub const HISTORY_COPIED: Str = Str::new("字幕文本已复制", "Subtitle text copied");
    pub const HISTORY_COPY: Str = Str::new("复制文本", "Copy text");
    pub const HISTORY_PREVIEW: Str = Str::new("字幕预览", "Subtitle preview");
    pub const HISTORY_NO_EDIT: Str = Str::new(
        "没有可编辑的时间轴或字幕文件",
        "No editable timeline or subtitle file",
    );
    pub const HISTORY_EDIT: Str = Str::new("编辑字幕", "Edit subtitles");
    pub const HISTORY_ALIGN: Str = Str::new("文稿打轴", "Script alignment");
    pub const HISTORY_GUIDE: Str = Str::new(
        "选择一条记录，查看字幕和任务信息。",
        "Select a record to see its subtitles and task details.",
    );
    pub const HISTORY_DETAIL: Str = Str::new("任务详情", "Task details");
    pub const HISTORY_EMPTY: Str = Str::new("还没有历史记录", "No history yet");
    pub const HISTORY_EMPTY_HINT: Str = Str::new(
        "转写成功后会留一份副本在这里；失败的记录不留",
        "Successful runs keep a copy here; failed ones are not kept",
    );
    pub const HISTORY_NO_MATCH: Str = Str::new("没有匹配的记录", "No matching records");
    pub const HISTORY_NO_MATCH_HINT: Str = Str::new(
        "换个关键词，或清除搜索查看全部",
        "Try another keyword, or clear the search to see everything",
    );
    pub const HISTORY_CLEAR_SEARCH: Str = Str::new("清除搜索", "Clear search");
    pub const HISTORY_SEARCH: Str = Str::new("搜索文件名或日期", "Search name or date");
    pub const HISTORY_SELECT_ALL: Str = Str::new("全选", "Select all");
    pub const HISTORY_EXPORT: Str = Str::new("导出…", "Export…");
    pub const HISTORY_EXPORT_ONE: Str = Str::new("导出这一行…", "Export this row…");
    pub const HISTORY_DELETE: Str = Str::new("删除", "Delete");
    pub const HISTORY_DELETE_DESC: Str = Str::new(
        "会同时删除磁盘上的历史文件，无法撤销。",
        "The history files on disk are deleted too. This cannot be undone.",
    );
    pub const HISTORY_EXPORT_TITLE: Str = Str::new("导出历史", "Export history");
    pub const HISTORY_EXPORT_PICK: Str = Str::new("选择导出目录", "Choose export folder");
    pub const HISTORY_EXPORT_CANCEL: Str = Str::new("取消", "Cancel");
    pub const HISTORY_NO_FORMATS: Str = Str::new(
        "选中的记录没有可导出的格式",
        "The selected records have no exportable format",
    );
    pub const HISTORY_DELETE_FAILED: Str = Str::new(
        "有历史记录删除失败",
        "Some history entries could not be deleted",
    );
    pub const HISTORY_EXPORT_FAILED: Str = Str::new("导出历史失败", "Failed to export history");

    pub const HW_NEW_GROUP: Str = Str::new("新建词组", "New group");
    pub const HW_SAVE: Str = Str::new("保存", "Save");
    pub const HW_ADD_WORD: Str = Str::new("添加", "Add");
    pub const HW_ADD_WORD_PLACEHOLDER: Str = Str::new(
        "输入热词，Enter 添加；可粘贴多个，用逗号分隔",
        "Type a word, Enter to add; paste several, separated by commas",
    );
    pub const HW_WORD_ADDED: Str = Str::new("已加词（记得保存）", "Word added (save to apply)");
    pub const HW_WORD_DUPLICATE: Str =
        Str::new("这个词已经在组里了", "That word is already in this group");
    pub const HW_NAME_EMPTY: Str = Str::new("组名不能为空", "Group name cannot be empty");
    pub const HW_NAME_DUPLICATE: Str =
        Str::new("已存在同名词组", "A group with that name already exists");
    pub const HW_EMPTY: Str = Str::new("还没有词组", "No hotword groups yet");
    pub const HW_EMPTY_HINT: Str = Str::new(
        "添加专有名词或易错词，支持热词的模型转写时会更准",
        "Add names and terms to help supported models recognize them",
    );
    pub const HW_GROUP_EMPTY: Str = Str::new("这一组还没有词", "This group has no words yet");
    pub const HW_SET_DEFAULT: Str = Str::new(
        "设为默认组：新加入的任务自动用这组热词",
        "Set as default; new tasks use this group",
    );
    pub const HW_DEFAULT_SET: Str = Str::new("设为默认组", "Set as default");
    pub const HW_DEFAULT_CLEAR: Str = Str::new("取消默认组", "Unset as default");
    pub const HW_RENAME: Str = Str::new("重命名", "Rename");
    pub const HW_COPY_WORD: Str = Str::new("复制这个词", "Copy word");
    pub const HW_WORD_COPIED: Str = Str::new("已复制这个词", "Word copied");
    pub const HW_REMOVE_WORD: Str = Str::new("删除这个词", "Remove word");
    pub const HW_DEFAULT_BADGE: Str = Str::new("默认组", "Default group");
    pub const HW_UNNAMED: Str = Str::new("未命名", "Untitled");
    pub const HW_DELETE_GROUP: Str = Str::new("删除这个词组", "Delete this group");
    pub const HW_DELETE_GROUP_TIP: Str = Str::new(
        "删除这个词组（保存后生效）",
        "Delete this group (applies on save)",
    );
    pub const HW_SAVED: Str = Str::new("热词已保存", "Hotwords saved");
    pub const HW_GROUP_DELETED: Str = Str::new(
        "已删除词组（保存后生效）",
        "Group deleted (applies on save)",
    );

    pub const STATS_YEAR_EMPTY: Str = Str::new("今年还没有任务", "No tasks this year yet");
    pub const STATS_YEAR_EMPTY_HINT: Str = Str::new(
        "跑完第一个任务后，这里会出现年度热力图",
        "Finish your first task and the year heatmap shows up here",
    );
    pub const STATS_TASKS: Str = Str::new("任务", "Tasks");
    pub const STATS_TASKS_TOTAL: Str = Str::new("任务数", "Total tasks");
    pub const STATS_OUTPUT: Str = Str::new("产出", "Output");
    pub const STATS_EFFICIENCY: Str = Str::new("效率", "Efficiency");
    pub const STATS_ACTIVE_DAYS: Str = Str::new("活跃天数", "Active days");
    pub const STATS_STREAK: Str = Str::new("最长连续", "Longest streak");
    pub const STATS_BEST_DAY: Str = Str::new("最忙一天", "Busiest day");
    pub const STATS_YEAR_TOTAL: Str = Str::new("今年累计", "This year");
    pub const STATS_NO_DATA: Str = Str::new("暂无数据", "No data");
    pub const STATS_SUCCESS: Str = Str::new("成功率", "Success");
    pub const STATS_SPEED: Str = Str::new("平均倍速", "Avg speed");
    pub const STATS_SAVED: Str = Str::new("节省时间", "Saved");
    pub const STATS_CUES: Str = Str::new("输出句数", "Lines");
    pub const STATS_HEATMAP_TITLE: Str =
        Str::new("每天处理了多少", "How much you processed each day");
    pub const STATS_LESS: Str = Str::new("少", "Less");
    pub const STATS_MORE: Str = Str::new("多", "More");
    pub const STATS_BY_MONTH: Str = Str::new("按月", "By month");
    pub const STATS_BY_MONTH_DESC: Str =
        Str::new("今年每月的处理时长", "Processed time each month this year");
    pub const STATS_LANGS: Str = Str::new("语言", "Languages");
    pub const STATS_LANGS_DESC: Str =
        Str::new("成功任务按源语言", "Successful tasks by source language");
    pub const STATS_NOT_THIS_YEAR: Str = Str::new("不在今年", "not this year");
    pub const STATS_HERO_LABEL: Str = Str::new("累计处理媒体", "Media processed");
    pub const STATS_DAILY_AVG: Str = Str::new("日均处理", "Daily average");
    pub const STATS_PROCESS_TIME: Str = Str::new("处理耗时", "Processing time");
    pub const STATS_FAILED: Str = Str::new("失败", "Failed");
    pub const STATS_OK: Str = Str::new("成功", "Succeeded");
    pub const STATS_TRANSCRIPT_TASKS: Str = Str::new("文稿匹配", "Script matched");
    pub const STATS_LONGEST: Str = Str::new("最长单条", "Longest media");
    pub const STATS_FASTEST: Str = Str::new("最快倍速", "Best speed");
    pub const STATS_BY_WEEKDAY: Str = Str::new("按星期", "By weekday");
    pub const STATS_BY_WEEKDAY_DESC: Str =
        Str::new("一周里哪天处理得最多", "Which weekday you process the most");
    pub const STATS_RECENT: Str = Str::new("本次会话", "This session");
    pub const STATS_RECENT_DESC: Str =
        Str::new("本次启动以来完成的任务", "Tasks finished since launch");
    pub const STATS_RECENT_EMPTY: Str =
        Str::new("这次还没跑过任务", "Nothing has run in this session");
    pub const STATS_TOOK: Str = Str::new("耗时", "took");
    pub const STATS_TREND: Str = Str::new("近 30 天", "Last 30 days");
    pub const STATS_TREND_DESC: Str = Str::new("每天处理的媒体时长", "Media processed each day");
    pub const STATS_TREND_FULL: Str = Str::new("满格 ≥1 小时", "Full bar ≥ 1h");

    pub const GUIDE_GO_QUEUE: Str = Str::new("前往语音转录", "Go to transcription");
    pub const WELCOME_DONE: Str = Str::new(
        "引导已完成，下次不再自动打开",
        "Guide finished; it will not open automatically again",
    );

    pub const S_UNSAVED: Str = Str::new("未保存", "Unsaved");
    pub const S_SAVE: Str = Str::new("保存", "Save");
    pub const S_NO_CHANGES: Str = Str::new("没有未保存的更改", "No unsaved changes");

    pub const WHY_LOCKED: Str = Str::new(
        "这一行正在跑，先停下再改",
        "This row is running; stop it first",
    );
    pub const WHY_NO_SCRIPT: Str = Str::new("这一行还没有文稿", "No script attached");
    pub const WHY_QUEUE_EMPTY: Str = Str::new("队列里还没有任务", "The queue is empty");
    pub const WHY_NO_PENDING: Str = Str::new("没有待处理的任务", "Nothing pending to start");
    pub const S_DISCARD: Str = Str::new("放弃", "Discard");
    pub const S_TAB_GENERAL: Str = Str::new("通用", "General");
    pub const S_TAB_OUTPUT: Str = Str::new("输出", "Output");
    pub const S_TAB_SYSTEM: Str = Str::new("系统", "System");

    pub const S_TAB_ENGINE: Str = Str::new("推理引擎", "Inference");
    pub const S_UI_LANG: Str = Str::new("界面语言", "Interface language");
    pub const S_THEME: Str = Str::new("主题风格", "Theme");
    pub const THEME_CELADON: Str = Str::new("青瓷", "Celadon");
    pub const THEME_PAPER: Str = Str::new("宣纸", "Paper");
    pub const THEME_MOONLIGHT: Str = Str::new("月白", "Moonlight");
    pub const THEME_PINE_SOOT: Str = Str::new("松烟", "Pine Soot");
    pub const THEME_DUSK_HILL: Str = Str::new("暮山", "Dusk Hill");
    pub const S_UI_LANG_SYSTEM: Str = Str::new("跟随系统", "System");
    pub const S_UI_LANG_ZH: Str = Str::new("中文", "中文");
    pub const S_DEFAULT_LANG: Str = Str::new("默认识别语言", "Default source language");
    pub const S_SOUND: Str = Str::new("提示音", "Sounds");
    pub const S_TRAY: Str = Str::new("关闭时隐藏到托盘", "Hide to tray on close");
    pub const S_VAD_REFINE: Str = Str::new("VAD 精修", "VAD refinement");
    pub const S_HINT_VAD_REFINE: Str =
        Str::new("跳过非语音段，可能漏掉歌声等", "Skips non-speech spans");

    pub const S_ALONGSIDE: Str = Str::new("保存到源文件旁边", "Save next to the source file");
    pub const S_OUTPUT_DIR: Str = Str::new("输出目录", "Output folder");
    pub const S_FORMATS: Str = Str::new("输出格式", "Formats");
    pub const S_ONE_FORMAT: Str =
        Str::new("至少保留一种输出格式", "Keep at least one output format");
    pub const S_BURN_MP4: Str = Str::new("同时导出字幕视频", "Export subtitled MP4");
    pub const S_HINT_BURN_MP4: Str = Str::new(
        "仅视频有效；另存带硬字幕的新 MP4，不覆盖原文件",
        "Video only; saves a new subtitled MP4 without overwriting the source",
    );
    pub const S_DEFAULT_STYLE: Str = Str::new("默认字幕样式", "Default subtitle style");
    pub const S_EDIT_STYLE: Str = Str::new("编辑", "Edit");
    pub const S_EDIT_STYLE_TIP: Str = Str::new(
        "在弹窗中另存新预设并设为默认字幕样式",
        "Save a new custom preset as the default subtitle style",
    );
    pub const DS_MODAL_TITLE: Str = Str::new("编辑默认字幕样式", "Edit default subtitle style");
    pub const DS_MODAL_HINT: Str = Str::new(
        "会另存为新自定义预设，并选为默认压制样式；需在偏好设置点「保存」后生效。不会修改当前打开的字幕。",
        "Saves as a new custom preset and selects it as the default burn style; click Save in Preferences to apply it. Open subtitles are not changed.",
    );
    pub const DS_SOURCE_LABEL: Str = Str::new("来源预设", "Source preset");
    pub const DS_NEW_NAME_LABEL: Str = Str::new("新预设名称", "New preset name");
    pub const DS_CONFIRM: Str = Str::new("另存为预设并选用", "Save as preset and use");
    pub const DS_COPY_SUFFIX: Str = Str::new(" 副本", " Copy");
    pub const DS_SAMPLE_TEXT: Str = Str::new("样例字幕：清晰可读", "Sample subtitle text");
    pub const DS_ERROR_NAME_DUPLICATE: Str = Str::new(
        "已存在同名预设，请换一个名称",
        "A preset with this name already exists",
    );
    pub const DS_CTRL_S_HINT: Str = Str::new(
        "弹窗打开时 Ctrl+S 不保存后台设置或字幕，请点「另存为预设并选用」。",
        "Ctrl+S does not save background settings or subtitles while this dialog is open. Use \"Save as preset and use\".",
    );
    pub const S_STYLE_BUILTIN: Str = Str::new("内置样式", "Built-in");
    pub const S_BURN_UNAVAILABLE: Str = Str::new(
        "当前环境暂不支持自动导出字幕视频，字幕文件仍会正常导出。",
        "Automatic video export is unavailable here. Subtitles still export normally.",
    );
    pub const S_POLISH: Str = Str::new("字幕美化", "Beautify subtitles");
    pub const S_HAN: Str = Str::new("中文字形", "Chinese script");
    pub const S_HAN_SIMPLIFIED: Str = Str::new("简体", "Simplified");
    pub const S_HAN_TRADITIONAL: Str = Str::new("繁体", "Traditional");
    pub const S_SEGMENT: Str = Str::new("字幕长度", "Subtitle length");
    pub const S_SEG_SHORT: Str = Str::new("短", "Short");
    pub const S_SEG_NORMAL: Str = Str::new("标准", "Normal");
    pub const S_SEG_LOOSE: Str = Str::new("宽松", "Loose");
    pub const S_BROWSE: Str = Str::new("选择…", "Browse…");

    // 行内说明：只给「标签看不出会改变什么」的那几行，不给每一行都挂一句。
    pub const S_HINT_DEFAULT_LANG: Str = Str::new(
        "「自动」按每段音频分别判断语种",
        "Auto detects the language of each segment",
    );
    pub const S_HINT_BATCH: Str = Str::new(
        "一次喂给模型几段，越大越吃显存",
        "How many segments go in at once; more uses more VRAM",
    );
    pub const S_HINT_RESIDENT: Str = Str::new(
        "模型留在显存里，下一个任务不用重新加载",
        "Models stay in VRAM, so the next task skips loading",
    );
    pub const S_HINT_POLISH: Str = Str::new(
        "只改标点与空格，不动文字",
        "Changes punctuation and spacing only",
    );
    pub const S_HINT_TRAY: Str = Str::new(
        "关掉窗口后，任务仍在后台继续",
        "Tasks keep running on window close",
    );
    pub const S_HINT_ALONGSIDE: Str =
        Str::new("关闭后可指定输出目录", "Off lets you pick an output folder");
    pub const S_HINT_FORMATS: Str = Str::new(
        "仅 TXT 无需时间轴，其余格式都需要",
        "Only TXT works without timing",
    );
    pub const S_HINT_SEGMENT: Str = Str::new(
        "中文按字数、英文按词数切行",
        "Chinese by characters, English by words",
    );
    // 一组取舍：每个选项一句「选它会怎样」。
    pub const S_OPT_UI_LANG_SYSTEM: Str = Str::new(
        "启动时按系统语言决定",
        "Decided by the system language at launch",
    );
    pub const S_OPT_UI_LANG_ZH: Str = Str::new("界面固定中文", "Chinese interface");
    pub const S_OPT_UI_LANG_EN: Str = Str::new("界面固定英文", "English interface");
    pub const S_OPT_BACKEND_AUTO: Str = Str::new(
        "有显卡用显卡，出错回落 CPU",
        "GPU when there is one, CPU if it fails",
    );
    pub const S_OPT_BACKEND_GPU: Str = Str::new(
        "只用显卡；没有就直接报错",
        "GPU only; fails when there is none",
    );
    pub const S_OPT_BACKEND_CPU: Str = Str::new("最慢，但最稳", "Slowest, most reliable");
    pub const S_OPT_SEG_SHORT: Str = Str::new("每行 16 字（中文）", "16 CJK characters per line");
    pub const S_OPT_SEG_NORMAL: Str = Str::new("每行 22 字（中文）", "22 CJK characters per line");
    pub const S_OPT_SEG_LOOSE: Str = Str::new("每行 28 字（中文）", "28 CJK characters per line");
    pub const S_OPT_HAN_SIMPLIFIED: Str = Str::new("输出转成简体", "Output Simplified Chinese");
    pub const S_OPT_HAN_TRADITIONAL: Str = Str::new("输出转成繁体", "Output Traditional Chinese");

    pub const MODELS_OPEN_ROOT: Str = Str::new("打开模型目录", "Open models folder");
    pub const MODELS_GROUP_ASR: Str = Str::new("转写模型", "Transcription models");
    pub const MODELS_GROUP_ASR_HINT: Str = Str::new(
        "并列可选；点标题设为默认，也可在「…」里设置",
        "All peer options; click a card title or use … to set default",
    );
    pub const MODELS_GROUP_ALIGN: Str = Str::new("时间轴模型", "Alignment models");
    pub const MODELS_GROUP_ALIGN_HINT: Str = Str::new(
        "仅安装管理；在各转写模型卡片上选择时间轴",
        "Install here; choose timing on each transcription model card",
    );
    pub const MODELS_GROUP_HOTWORD: Str = Str::new("热词模型", "Hotword model");
    pub const MODELS_GROUP_HOTWORD_HINT: Str = Str::new(
        "辅助用途：仅 Qwen 中文任务启用热词时自动使用，与转写模型共用模型文件",
        "Auxiliary: used for Qwen Chinese hotwords; shares model files with transcription models",
    );
    pub const MODELS_SUMMARY_ASR: Str = Str::new("转写", "Transcription");
    pub const MODELS_SUMMARY_ALIGN: Str = Str::new("时间轴", "Timing");
    pub const MODELS_SUMMARY_VAD: Str = Str::new("VAD", "VAD");
    pub const MODELS_VAD_BUILTIN: Str = Str::new("内置", "Built-in");
    pub const MODELS_VARIANT_STANDARD: Str = Str::new("原版", "Standard");
    pub const MODELS_BADGE_11_LANGS: Str = Str::new("11 语", "11 langs");
    pub const MODELS_BADGE_14_LANGS: Str = Str::new("14 语", "14 langs");
    pub const MODELS_BADGE_5_LANGS: Str = Str::new("5 语", "5 langs");
    pub const MODELS_BADGE_25_LANGS: Str = Str::new("25 语", "25 langs");
    pub const MODELS_BADGE_30_LANGS: Str = Str::new("30 语", "30 langs");
    pub const MODELS_BADGE_1600_LANGS: Str = Str::new("1600+ 语", "1,600+ langs");
    pub const MODELS_BADGE_HOTWORD: Str = Str::new("支持热词", "Hotwords");
    pub const MODELS_BADGE_NATIVE_TIMING: Str = Str::new("内置时间轴", "Built-in timing");
    pub const TIMING_NONE: Str = Str::new("无需时间轴", "No timeline needed");
    pub const MODELS_BADGE_ZH: Str = Str::new("中文", "Chinese");
    pub const MODELS_BADGE_HOTWORD_USE: Str = Str::new("热词", "Hotwords");
    pub const MODELS_NATIVE_TS: Str = Str::new("时间轴", "Timestamps");
    pub const MODELS_TIMING_SEG_BUILTIN: Str = Str::new("内置", "Built-in");
    pub const MODELS_TIMING_SEG_ULTRA: Str = Str::new("Ultra", "Ultra");
    pub const MODELS_TIMING_SEG_CTC: Str = Str::new("CTC", "CTC");
    pub const MODELS_SCORE_ACCURACY: Str = Str::new("精度", "Accuracy");
    pub const MODELS_SCORE_TIMING: Str = Str::new("时间精度", "Timing");
    pub const MODELS_SCORE_SPEED: Str = Str::new("速度", "Speed");
    pub const MODELS_SCORE_ZH: Str = Str::new("中文", "Chinese");
    pub const MODELS_SCORE_EN: Str = Str::new("英文", "English");
    pub const MODELS_SCORE_EU: Str = Str::new("欧洲语言", "European");
    pub const MODELS_NATIVE_TS_HINT: Str =
        Str::new("无需外挂时间轴模型", "No external aligner needed");
    pub const MODELS_CLEAN: Str = Str::new("口语净化", "Clean speech");
    pub const MODELS_CLEAN_HINT: Str = Str::new(
        "自动去除口头禅与重复词，输出更整洁的字幕文本",
        "Remove filler words and repetitions for cleaner transcripts",
    );
    pub const MODELS_OPT_MODEL: Str = Str::new("模型", "Model");
    pub const MODELS_HINT_STANDARD: Str =
        Str::new("原版权重，精度最高", "Original weights, the most accurate");
    pub const MODELS_HINT_INT8: Str = Str::new(
        "8 位量化：下载体积更小、通常显存占用更低",
        "8-bit quantized: smaller download, usually lower VRAM",
    );
    pub const MODELS_HINT_BUILTIN: Str = Str::new(
        "模型自带词级时间轴，不用外挂时间轴模型",
        "The model emits word-level timestamps on its own, no aligner needed",
    );
    pub const MODELS_HINT_ULTRA: Str = Str::new(
        "Qwen3 时间轴模型：时间精度最高",
        "Qwen3 aligner: the most precise timestamps",
    );
    pub const MODELS_HINT_CTC: Str = Str::new(
        "CTC 时间轴模型：更快，时间精度略粗",
        "CTC aligner: faster, coarser timestamps",
    );
    pub const MODELS_ACTIVE: Str = Str::new("当前", "Active");
    pub const MODELS_DOWNLOAD_SIZE: Str = Str::new("下载体积", "Download size");
    pub const MODELS_STATE_READY: Str = Str::new("已就绪", "Ready");
    pub const MODELS_STATE_INCOMPLETE: Str = Str::new("文件不完整", "Incomplete");
    pub const MODELS_STATE_ABSENT: Str = Str::new("未下载", "Not downloaded");
    pub const MODELS_ACT_DOWNLOAD: Str = Str::new("下载", "Download");
    pub const MODELS_DOWNLOAD: Str = Str::new("下载", "Download");
    pub const MODELS_ACT_CANCEL: Str = Str::new("取消", "Cancel");
    pub const MODELS_ACT_SET_DEFAULT: Str = Str::new("设为默认", "Set as default");
    pub const MODELS_ACT_OPEN_DIR: Str = Str::new("打开文件夹", "Open folder");
    pub const SAVE_FIRST: Str = Str::new("先保存设置再继续", "Save settings before continuing");
    pub const MODELS_ACT_PICK_DIR: Str = Str::new("选择目录…", "Choose folder…");
    pub const MODELS_ACT_RESET_DIR: Str = Str::new("恢复默认目录…", "Reset to default folder…");
    pub const MODELS_ACT_MORE: Str = Str::new("模型目录操作", "Model folder actions");
    pub const MODELS_DIR_RESET: Str = Str::new("已恢复默认目录", "Default folder restored");
    pub const MODELS_RESET_DIR_TITLE: Str =
        Str::new("恢复默认目录？", "Reset to the default folder?");
    pub const MODELS_RESET_DIR_BODY: Str = Str::new(
        "自定义路径会清掉，模型回到安装目录下的默认位置。",
        "The custom path is cleared and the model returns to its default folder.",
    );
    pub const MODELS_RESET_DIR_OK: Str = Str::new("恢复默认目录", "Reset folder");
    pub const GUIDE_GO_MODELS: Str = Str::new("打开模型库", "Open models");
    pub const MODELS_INFO_LANGS: Str = Str::new("语言", "Languages");
    pub const MODELS_INFO_FIT: Str = Str::new("特点", "Strong at");
    pub const MODELS_INFO_FOR: Str = Str::new("适合", "Good for");
    pub const MODELS_INFO_USE: Str = Str::new("用途", "Use");
    pub const MODELS_INFO_SIZE: Str = Str::new("下载体积", "Download size");
    pub const MODELS_INFO_TIMING: Str = Str::new("时间戳", "Timestamps");
    pub const MODELS_INFO_VARIANT: Str = Str::new("其他版本", "Other versions");
    pub const MODELS_TIMING_NATIVE: Str = Str::new(
        "内置词级时间轴（可切换为外挂时间轴模型）",
        "Built-in word timings (or switch to an external aligner)",
    );
    pub const MODELS_TIMING_FROM_ALIGNER: Str =
        Str::new("由时间轴模型产出", "Produced by the alignment model");
    pub const MODELS_TIMING_PER_CHAR: Str =
        Str::new("逐字边界，细到 10 ms", "Per character, down to 10 ms");
    pub const MODELS_TIMING_WHOLE: Str = Str::new("整段一次生成时间轴", "Whole script in one pass");
    pub const MODELS_TIMING_NONE: Str = Str::new("不产出时间轴", "No timestamps");
    pub const LANG_AUTO_LABEL: Str = Str::new("自动检测", "Auto-detect");
    pub const LANG_AUTO_SHORT: Str = Str::new("自动", "AUTO");
    pub const LANG_PICKER_LESS: Str = Str::new("收起", "Show less");
    pub const QUEUE_LANG_UNSUPPORTED: Str = Str::new(
        "当前模型不支持此语言，请点开切换语言或在模型页更换模型",
        "Unsupported by the active models; pick another language or switch models",
    );

    pub const ADD_MEDIA_FILTER: Str = Str::new("音视频", "Media");
    pub const MATCH_CTC_OPEN: Str = Str::new(
        "查看 CTC 时间轴模型。文稿匹配固定使用 CTC 时间轴模型，不受转写模型的时间轴选择影响。",
        "View CTC timing model. Script matching always uses the CTC timing model, unaffected by the ASR model's timing choice.",
    );
    pub const MATCH_CTC_MISSING: Str = Str::new(
        "文稿匹配需要 CTC，前往下载。文稿匹配固定使用 CTC 时间轴模型，不受转写模型的时间轴选择影响。",
        "Script matching needs CTC · View download. Script matching always uses the CTC timing model, unaffected by the ASR model's timing choice.",
    );
    pub const QUEUE_MEDIA_ONLY_NOTICE: Str =
        Str::new("请在「文稿匹配」添加文稿", "Add scripts in Script matching");
    pub const DROP_NOTHING_ADDED: Str = Str::new(
        "没有可添加的文件：支持音视频与 TXT / SRT / VTT / ASS 文稿，已在队列里的会跳过",
        "Nothing to add: media and TXT / SRT / VTT / ASS scripts are accepted; items already in the queue are skipped",
    );
    pub const TR_SAVE_READONLY_FORMAT: Str = Str::new(
        "VTT / ASS 仅提取正文用于打轴，不回写原文件",
        "VTT / ASS text is staged for alignment; source file isn't overwritten",
    );
    pub const ADD_FILE_TITLE: Str = Str::new("添加音视频或文稿", "Add media or script");
    pub const ADD_FILE_FILTER: Str = Str::new(
        "音视频 / TXT / SRT / VTT / ASS",
        "Media / TXT / SRT / VTT / ASS",
    );

    pub const S_MODEL_CANCEL: Str = Str::new("取消下载", "Cancel download");

    pub const S_BACKEND: Str = Str::new("推理后端", "Backend");
    pub const S_BATCH: Str = Str::new("批大小", "Batch size");
    pub const S_BATCH_LESS: Str = Str::new("减小", "Decrease");
    pub const S_BATCH_MORE: Str = Str::new("加大", "Increase");
    pub const S_AUTO: Str = Str::new("自动", "Auto");

    pub const S_LANG_FALLBACK: Str = Str::new("中文普通话", "Chinese Mandarin");

    pub const S_CONFIG_FILE: Str = Str::new("配置文件", "Config file");
    pub const S_COPY_PATH: Str = Str::new("复制路径", "Copy path");
    pub const S_RESET: Str = Str::new("恢复默认", "Restore defaults");
    pub const S_RESET_LABEL: Str = Str::new("重置所有设置", "Reset all settings");
    pub const S_RESTART_SETUP: Str = Str::new("初始引导", "Setup");
    pub const S_TASK_LOG: Str = Str::new("任务日志", "Task log");
    pub const S_LOG_OPEN: Str = Str::new("打开", "Open");
    pub const S_LOG_REVEAL: Str = Str::new("定位", "Show in folder");
    pub const S_LOG_COPY: Str = Str::new("复制日志路径", "Copy log path");
    pub const S_LOG_CLEAR: Str = Str::new("清空", "Clear");

    pub const FEEDBACK: Str = Str::new("反馈问题", "Report a problem");
    pub const FEEDBACK_BUTTON: Str = Str::new("打开 issue 页", "Open the issue page");
    pub const FEEDBACK_OPENED: Str = Str::new(
        "已复制日志并打开 issue 页",
        "Log copied; the issue page is open",
    );
    pub const FEEDBACK_NO_LOG: Str = Str::new(
        "已打开 issue 页（暂无任务日志，诊断摘要已在正文中）",
        "The issue page is open (no task log yet; diagnostics are in the body)",
    );
    pub const LOG_CLEAR_TITLE: Str = Str::new("清空任务日志?", "Clear the task log?");
    pub const LOG_CLEAR_DESC: Str = Str::new(
        "失败与崩溃的本地记录会被删除，无法撤销。",
        "Local failure and crash records will be deleted. This cannot be undone.",
    );

    pub const S_UPDATE: Str = Str::new("版本与更新", "Version and updates");
    pub const S_REPO_PAGE: Str = Str::new("打开 GitHub 项目页", "Open the GitHub repository");
    pub const S_HOMEPAGE: Str = Str::new("打开主页 · oneasr.app", "Open homepage · oneasr.app");
    pub const UPDATE_CHECK: Str = Str::new("检查更新", "Check for updates");
    pub const UPDATE_CHECKING: Str = Str::new("检查中…", "Checking…");
    pub const UPDATE_RECHECK: Str = Str::new("重新检查", "Check again");
    pub const UPDATE_RETRY: Str = Str::new("重试", "Retry");
    pub const UPDATE_AVAILABLE: Str = Str::new("发现新版本", "Update available");

    pub const UPDATE_LATEST: Str = Str::new("已是最新", "Up to date");
    pub const UPDATE_CURRENT: Str = Str::new("当前版本", "Current version");
    pub const UPDATE_FAILED: Str = Str::new("无法检查更新", "Could not check for updates");
    pub const LOG_CLEARED: Str = Str::new("日志已清空", "Log cleared");

    pub const PATH_COPIED: Str = Str::new("路径已复制", "Path copied");
    pub const NO_PENDING: Str = Str::new("没有待处理的任务", "No pending tasks");
    pub const SCRIPT_ATTACHED_OK: Str = Str::new("已挂上文稿", "Script attached");
    pub const SCRIPT_NO_MEDIA: Str = Str::new(
        "没有可配对的媒体：把它和同名音视频一起拖进来，或在某一行上点「挂载文稿」",
        "No matching media: drop it together with the same-named audio/video, or use Attach script on a row",
    );
    pub const SPLITTING: Str = Str::new("正在断句…", "Splitting…");
    pub const SPLIT_DONE: Str = Str::new("已按长度断句", "Long lines split");
    pub const POLISHED: Str = Str::new("已美化", "Beautified");
    pub const SERVE_DIED: Str = Str::new("引擎线程意外退出", "Engine thread exited");

    pub const SETTINGS_RESIDENT: Str = Str::new("常驻模型", "Keep models loaded");

    pub const ENGINE_RESIDENT_TIP: Str = Str::new(
        "留在内存里，队列清空后释放",
        "Stays loaded until the queue finishes",
    );
    pub const ENGINE_RESIDENT_BADGE: Str = Str::new("常驻", "Resident");
    pub const ENGINE_SWITCH: Str = Str::new("点击切换模型", "Click to switch model");
    pub const ENGINE_OPEN_MODELS: Str = Str::new("打开模型页", "Open models");
    pub const DOWNLOAD_CANCELLED: Str = Str::new("下载已取消", "Download cancelled");
    pub const SETTINGS_SAVED_OK: Str = Str::new("设置已保存", "Settings saved");
    pub const SETTINGS_DISCARDED: Str = Str::new("已放弃未保存的改动", "Unsaved changes discarded");
    pub const DEFAULTS_RESTORED: Str = Str::new(
        "已恢复默认值（保存后生效）",
        "Defaults restored (applies on save)",
    );
    pub const PATH_UPDATED: Str =
        Str::new("已更新路径（记得保存）", "Folder updated (save to apply)");
    /// 模型页改目录是立即落盘的，通知不带「记得保存」。
    pub const PATH_SAVED: Str = Str::new("已更新路径", "Folder updated");
    pub const GROUP_NAME: Str = Str::new("组名", "Group name");

    pub const DIRTY_SETTINGS: Str = Str::new("设置有未保存的改动", "Settings have unsaved changes");
    pub const DIRTY_HOTWORDS: Str = Str::new("热词有未保存的改动", "Hotwords have unsaved changes");
    pub const DIRTY_GO_SAVE: Str = Str::new("去处理", "Review");
    pub const SAVE_SHORTCUT: Str = Str::new("保存（{mod}S）", "Save ({mod}S)");
    pub const SAVED_ALL: Str = Str::new("已保存", "Saved");
    pub const QUIT_UNSAVED_TITLE: Str =
        Str::new("退出前还有未保存的改动", "Unsaved changes before quitting");
    pub const QUIT_RUNNING_TITLE: Str = Str::new("任务还在运行", "A task is still running");
    pub const QUIT_SAVE_EXIT: Str = Str::new("保存并退出", "Save and quit");
    pub const QUIT_DISCARD_EXIT: Str = Str::new("放弃并退出", "Discard and quit");
    pub const QUIT_STOP_EXIT: Str = Str::new("停止并退出", "Stop and quit");
    pub const QUIT_KEEP_EDITING: Str = Str::new("继续编辑", "Keep editing");
    pub const QUIT_SAVE_FAILED: Str =
        Str::new("保存失败，已取消退出", "Save failed; quit cancelled");
    pub const QUIT_RUNNING_BODY: Str = Str::new(
        "还有任务在运行，退出会先停止它。",
        "A task is running; quitting will stop it first.",
    );
    pub const QUIT_UNSAVED_BODY: Str = Str::new("未保存：", "Unsaved: ");
    pub const POLISH_TITLE: Str = Str::new("整理文稿…", "Polish script…");
    pub const POLISH_BODY: Str = Str::new(
        "按文本内容逐行整理标点、全半角与汉字间距：纯 ASCII 英文行可能保持原样，中英文混排可能调整 ASCII 标点（如逗号、句点、引号）。点「保存文稿」会把当前改动写入源文件；开始匹配或启动任务时也会先保存可回写的未保存文稿（行数变化的 SRT 留在内存），只读格式（VTT/ASS）或无源路径文稿不会写回原文件。",
        "Cleans up punctuation, full/half-width characters and spacing line by line from text content: pure ASCII English lines may stay unchanged, while ASCII punctuation (commas, periods, quotes) in mixed Chinese-English lines may be adjusted. Clicking Save script writes current edits to the source file; starting a match or task also saves dirty scripts that can be written back (SRTs whose line count changed stay in memory). Read-only formats (VTT/ASS) and scripts without a source path are never written back to their original file.",
    );
    pub const POLISH_OK: Str = Str::new("整理文稿…", "Polish script…");
    pub const POLISHED_SCRIPT: Str = Str::new("已整理文稿", "Script polished");
    pub const RESET_SETTINGS_TITLE: Str =
        Str::new("恢复全部默认设置？", "Restore all default settings?");
    pub const RESET_SETTINGS_BODY: Str = Str::new(
        "所有设置会回到默认值；界面语言保持不变，保存后才落盘。",
        "All settings return to their defaults; the UI language is kept and nothing is written until you save.",
    );
    pub const RESET_SETTINGS_OK: Str = Str::new("恢复默认", "Restore defaults");
    pub const HW_DELETE_TITLE: Str = Str::new("删除这个词组？", "Delete this group?");
    pub const HW_DELETE_OK: Str = Str::new("删除词组", "Delete group");
    pub const SPLIT_NO_CHANGE: Str =
        Str::new("已是当前断句，无需调整", "Already segmented cleanly");
    pub const TASK_START_ALIGN: Str = Str::new("开始匹配", "Start matching");
    pub const MATCH_REMATCH: Str = Str::new("重新匹配", "Rematch");
    pub const TASK_STOP_ALIGN: Str = Str::new("停止时间轴", "Stop aligning");

    pub const MODEL_TYPE_ASR: Str = Str::new("语音识别", "Speech recognition");
    pub const MODEL_TYPE_ALIGN: Str = Str::new("时间轴", "Alignment");

    pub const MODEL_LANGS_ASR: Str = Str::new(
        "30 种语言（中英粤日韩及欧亚多语种）",
        "30 languages (zh en yue ja ko & Eurasian)",
    );
    pub const MODEL_LANGS_CTC: Str = Str::new(
        "1600+ 种语言，无需语言提示",
        "1,600+ languages, no language hint needed",
    );
    pub const MODEL_LANGS_ALIGN: Str = Str::new(
        "11 种：中英粤日韩法德意西葡俄",
        "11: zh en yue ja ko fr de it es pt ru",
    );
    pub const MODEL_LANGS_SV: Str = Str::new("5 种：中粤英日韩", "5: zh yue en ja ko");
    pub const MODEL_LANGS_FLUID: Str = Str::new(
        "25 种语言（英法德西意葡俄等）",
        "25 languages (en fr de es it pt ru…)",
    );
    pub const MODEL_LANGS_COHERE: Str = Str::new(
        "14 种语言（中英日韩与欧亚多语种）",
        "14 languages (zh en ja ko & Eurasian)",
    );
    pub const MODEL_FIT_ASR_SMALL: Str = Str::new(
        "短音频、日常转写、低显存机器",
        "Short audio, everyday work, low VRAM",
    );
    pub const MODEL_FIT_ASR_LARGE: Str = Str::new(
        "长音频、会议、噪声环境",
        "Long audio, meetings, noisy rooms",
    );
    pub const MODEL_FIT_CTC: Str = Str::new(
        "多语种时间轴、文稿匹配、低显存机器",
        "Multilingual timing, script matching, low VRAM",
    );
    pub const MODEL_FIT_ALIGN: Str = Str::new(
        "逐字时间轴、精细字幕排版",
        "Per-character timing, fine subtitle layout",
    );
    pub const MODEL_FIT_SV: Str = Str::new(
        "中文专有名词多的素材",
        "Footage full of Chinese proper nouns",
    );
    pub const MODEL_FIT_FLUID: Str = Str::new(
        "内置词级时间轴，无需外挂时间轴模型 · CC BY 4.0",
        "Built-in word timings, no separate aligner · CC BY 4.0",
    );
    pub const MODEL_FIT_COHERE: Str = Str::new(
        "内置 10ms 词级时间轴，长音频一段转完",
        "Built-in 10 ms word timings, long audio in one pass",
    );
    pub const MODEL_USE_TRANSCRIBE: Str = Str::new("转写", "Transcribe");
    pub const MODEL_USE_SCRIPT: Str = Str::new("时间轴/文稿匹配", "Timing / Scripts");
    pub const MODEL_USE_ALIGN: Str = Str::new("时间轴", "Timing");
    pub const MODEL_USE_HOTWORD: Str = Str::new("热词粗转", "Hotwords");
    pub const MODEL_WHEN_REQUIRED: Str = Str::new("必装一个", "Required");
    pub const MODEL_WHEN_SCRIPT: Str = Str::new("出字幕或挂文稿时", "For subtitles or scripts");
    pub const MODEL_WHEN_SUBTITLE: Str = Str::new("出字幕时", "For subtitles");
    pub const MODEL_WHEN_HOTWORD: Str = Str::new("用热词时", "For hotwords");
    pub const MODEL_QUANT_INT8: Str = Str::new("有量化版", "Quantized available");
    pub const MODEL_NANO_SUMMARY: Str = Str::new(
        "显存占用更低、速度更快，精度略低",
        "Lower VRAM, faster, slightly less accurate",
    );
    pub const MODEL_06B_SUMMARY: Str = Str::new("又快又省显存", "Fast, low VRAM");
    pub const MODEL_17B_SUMMARY: Str = Str::new("更准，扛长音频", "Most accurate");
    pub const MODEL_CTC_SUMMARY: Str = Str::new(
        "1600+ 语快速时间轴，兼顾文稿匹配",
        "Fast 1,600+ language timing & script matching",
    );
    pub const MODEL_QWEN_ALIGN_SUMMARY: Str = Str::new("边界细到 10 ms", "10 ms boundaries");
    pub const MODEL_SENSEVOICE_SUMMARY: Str = Str::new("轻量，多语种", "Light and multilingual");
    pub const MODEL_FLUID_SUMMARY: Str = Str::new(
        "多语种，内置词级时间轴",
        "Multilingual, built-in word timing",
    );
    pub const MODEL_COHERE_SUMMARY: Str = Str::new(
        "长音频一次转完，自带词级时间轴",
        "Long audio in one pass, with word timings",
    );
    pub const GUIDE_RESTART_SETUP: Str = Str::new("重新引导", "Rerun setup");

    pub const SETUP_SKIP: Str = Str::new("暂时跳过", "Skip for now");
    pub const SETUP_BACK: Str = Str::new("返回", "Back");
    pub const SETUP_BACK_SETTINGS: Str = Str::new("返回设置", "Back to Settings");
    pub const SETUP_NEXT: Str = Str::new("下一步", "Next");
    pub const SETUP_RECOMMENDED: Str = Str::new("推荐", "Recommended");
    pub const SETUP_READY: Str = Str::new("已就绪", "Ready");
    pub const SETUP_NOT_DOWNLOADED: Str = Str::new("未下载", "Not downloaded");
    pub const SETUP_NOT_NEEDED: Str = Str::new("本次无需下载", "Not needed this time");
    pub const SETUP_ROLE_ASR: Str = Str::new("转写模型", "Speech model");
    pub const SETUP_ROLE_ALIGN: Str = Str::new("时间轴模型", "Alignment model");
    pub const SETUP_DOWNLOAD: Str = Str::new("下载", "Download");
    pub const SETUP_RETRY: Str = Str::new("重试", "Retry");
    pub const SETUP_CANCEL: Str = Str::new("取消", "Cancel");
    pub const SETUP_LATER: Str = Str::new("稍后再下", "Download later");
    pub const SETUP_DOWNLOADING: Str = Str::new("下载中…", "Downloading…");
    pub const SETUP_BACKGROUND: Str = Str::new("后台下载，先进入工作台", "Continue in background");
    pub const SETUP_GO_MODELS: Str = Str::new("去模型库", "Open Models");
    pub const SETUP_ENTER: Str = Str::new("进入工作台", "Open workspace");

    pub const SETUP_LANG_TITLE: Str = Str::new(
        "平时主要转写什么语言？",
        "What language do you transcribe most?",
    );
    pub const SETUP_LANG_HINT: Str = Str::new(
        "设为新任务的默认识别语言；之后在队列里可按文件单独修改。",
        "Sets the default source language for new tasks. You can override it per file in the queue.",
    );
    pub const SETUP_LANG_MORE: Str = Str::new("更多", "More");
    pub const SETUP_LANG_PICK_OTHER: Str = Str::new("选择其他语言…", "Choose another language…");
    pub const SETUP_STEP_NAME_LANGUAGE: Str = Str::new("识别语言", "Language");
    pub const SETUP_STEP_NAME_FORMATS: Str = Str::new("字幕格式", "Output formats");
    pub const SETUP_STEP_NAME_ASR: Str = Str::new("转写模型", "Speech model");
    pub const SETUP_STEP_NAME_ALIGNER: Str = Str::new("时间轴模型", "Alignment model");
    pub const SETUP_PICK_DIR_TIP: Str = Str::new("选择已有目录", "Choose existing folder");
    pub const SETUP_FMT_TITLE: Str = Str::new(
        "需要输出哪些字幕格式？",
        "Which output formats do you need?",
    );
    pub const SETUP_FMT_HINT: Str = Str::new(
        "可多选，至少保留一种；SRT / VTT / ASS / LRC / JSON 需要时间轴，仅选 TXT 时无需下载时间轴模型。",
        "Select one or more. SRT, VTT, ASS, LRC, and JSON need timing; TXT only skips the alignment model.",
    );
    pub const SETUP_FMT_SRT: Str = Str::new("SRT · 通用字幕", "SRT · Standard subtitles");
    pub const SETUP_FMT_SRT_DESC: Str = Str::new(
        "带时间轴，绝大多数播放器与剪辑软件直接支持",
        "Timed subtitles supported by most players and editors",
    );
    pub const SETUP_FMT_VTT: Str = Str::new("VTT · 网页字幕", "VTT · Web subtitles");
    pub const SETUP_FMT_VTT_DESC: Str = Str::new(
        "网页播放器与 HLS 流媒体通用",
        "For web players and HLS streaming",
    );
    pub const SETUP_FMT_ASS: Str = Str::new("ASS · 样式字幕", "ASS · Styled subtitles");
    pub const SETUP_FMT_ASS_DESC: Str = Str::new(
        "带时间轴与样式定义，适合后续排版与压制硬字幕",
        "Timed and styled, ready for layout tweaks and hard-sub burning",
    );
    pub const SETUP_FMT_LRC: Str = Str::new("LRC · 歌词字幕", "LRC · Synced lyrics");
    pub const SETUP_FMT_LRC_DESC: Str = Str::new(
        "标准 LRC 时间轴，音乐播放器听歌或有声书可直接显示",
        "Standard LRC timestamps for music players and audiobooks",
    );
    pub const SETUP_FMT_TXT: Str = Str::new("TXT · 纯文本稿", "TXT · Plain text");
    pub const SETUP_FMT_TXT_DESC: Str = Str::new(
        "不含时间轴，适合整理文字记录与文稿",
        "Text only without timestamps, ideal for notes and drafts",
    );
    pub const SETUP_FMT_JSON: Str = Str::new("JSON · 带时间轴数据", "JSON · Timed data");
    pub const SETUP_FMT_JSON_DESC: Str = Str::new(
        "带时间戳的逐句数据，方便后续程序处理",
        "Timestamped segments for downstream tooling",
    );
    pub const SETUP_ASR_TITLE: Str =
        Str::new("选择语音转写模型", "Choose a speech recognition model");
    pub const SETUP_ASR_HINT: Str = Str::new(
        "决定转写速度、准确度与显存占用，之后随时可在模型页切换。",
        "Balances speed, accuracy, and VRAM. You can switch anytime in Models.",
    );
    pub const SETUP_ASR_MORE: Str = Str::new("更多模型", "More models");
    pub const SETUP_ASR_LESS: Str = Str::new("收起", "Less");
    pub const SETUP_ALIGN_TITLE: Str =
        Str::new("选择时间轴模型", "Choose a timestamp alignment model");
    pub const SETUP_ALIGN_QWEN_DESC: Str = Str::new(
        "精度高（11 语），逐字时间轴适合字幕排版；出 SRT / ASS 时推荐",
        "High precision (11 langs), word-level timing for subtitles; recommended for SRT / ASS",
    );
    pub const SETUP_ALIGN_CTC_DESC: Str = Str::new(
        "支持 1600+ 语言、速度快显存省；同时用于文稿匹配",
        "1,600+ languages, fast and low VRAM; also used for script matching",
    );
    pub const SETUP_ASR_06B_DESC: Str = Str::new(
        "又快又省显存，适合短音频与日常转写",
        "Fast and low-VRAM, for short audio and everyday work",
    );
    pub const SETUP_ASR_17B_DESC: Str = Str::new(
        "更准，适合长音频、会议与嘈杂环境",
        "More accurate, for long audio, meetings and noisy rooms",
    );
    pub const SETUP_ASR_FLUID_DESC: Str = Str::new(
        "25 种语言，内置词级时间轴，不用另装时间轴模型",
        "25 languages, built-in word timings, no separate aligner needed",
    );
    pub const SETUP_ASR_COHERE_DESC: Str = Str::new(
        "14 种语言，内置 10ms 词级时间轴，长音频一段转完",
        "14 languages, built-in 10 ms word timings, long audio in one pass",
    );
    pub const SETUP_ASR_NANO_DESC: Str = Str::new(
        "更小的规格：显存占用更低、速度更快，精度略低",
        "A smaller build: lower VRAM, faster, slightly less accurate",
    );
    pub const SETUP_ASR_SENSEVOICE_DESC: Str = Str::new(
        "中英日韩粤五种语言，权重不到 1 GB，轻量快速",
        "Chinese, English, Japanese, Korean, Cantonese; under 1 GB, light and fast",
    );
    pub const SETUP_ALIGN_HINT: Str = Str::new(
        "用于为字幕生成精确时间轴；两个模型定位不同，可按使用习惯二选一。",
        "Generates subtitle timestamps. Both models are active options; pick what fits your workflow.",
    );
    pub const SETUP_ALIGN_HINT_TXT_ONLY: Str = Str::new(
        "当前仅选了纯 TXT 输出，下一步不会下载时间轴模型；这里仅预设未来出 SRT / ASS 时的默认项。",
        "With TXT-only selected, no alignment model will be downloaded next. Your choice is saved for future SRT/ASS exports.",
    );
    pub const SETUP_DOWNLOAD_TITLE: Str = Str::new("下载所需模型", "Download required models");
    pub const SETUP_DOWNLOAD_HINT: Str = Str::new(
        "权重保存在本机，下载完成后即可完全离线使用。",
        "Weights are stored locally so OneAsr works completely offline.",
    );
    pub const SETUP_DONE_READY_TITLE: Str = Str::new("全部就绪，可以开始了", "You're all set");
    pub const SETUP_DONE_READY_HINT: Str = Str::new(
        "你的偏好与本机模型均已就绪，现在就能转写音视频。",
        "Your preferences and local models are ready for offline transcription.",
    );
    pub const SETUP_DONE_SAVED_TITLE: Str = Str::new("偏好已保存", "Preferences saved");
    pub const SETUP_DONE_SAVED_HINT: Str = Str::new(
        "所需模型尚未下载，可随时在「模型」页下载或指定已有目录。",
        "Required models aren't downloaded yet. You can download them or pick existing folders anytime in Models.",
    );
    pub const SETUP_DONE_MISSING_LABEL: Str = Str::new("模型状态", "Model status");

    // ---- 快捷键注册表 / 快捷键一览 / 设置页快捷键区 ----
    pub const SC_GROUP_PLAYBACK: Str = Str::new("播放", "Playback");
    pub const SC_GROUP_PROOFREADING: Str = Str::new("校对", "Proofreading");
    pub const SC_GROUP_TIMING: Str = Str::new("时间与分割", "Timing & split");
    pub const SC_GROUP_SELECTION: Str = Str::new("选择与导航", "Selection & navigation");
    pub const SC_GROUP_GLOBAL: Str = Str::new("全局", "Global");

    pub const SC_PLAY_TOGGLE: Str = Str::new("播放 / 暂停", "Play / pause");
    pub const SC_SEEK_BACK: Str = Str::new("后退 1 秒", "Back 1 second");
    pub const SC_SEEK_FORWARD: Str = Str::new("前进 1 秒", "Forward 1 second");
    pub const SC_SEEK_BACK_5: Str = Str::new("后退 5 秒", "Back 5 seconds");
    pub const SC_SEEK_FORWARD_5: Str = Str::new("前进 5 秒", "Forward 5 seconds");
    pub const SC_FRAME_PREV: Str = Str::new("上一帧", "Previous frame");
    pub const SC_FRAME_NEXT: Str = Str::new("下一帧", "Next frame");
    pub const SC_SHUTTLE_BACK: Str = Str::new("倒带", "Shuttle back");
    pub const SC_SHUTTLE_PAUSE: Str = Str::new("停止倒带 / 快进", "Stop shuttle");
    pub const SC_SHUTTLE_FORWARD: Str = Str::new("快进", "Shuttle forward");
    pub const SC_SPEED_DOWN: Str = Str::new("减速", "Slower");
    pub const SC_SPEED_UP: Str = Str::new("加速", "Faster");
    pub const SC_MUTE_TOGGLE: Str = Str::new("静音", "Mute");
    pub const SC_LOOP_CUE: Str = Str::new("循环当前条", "Loop current cue");
    pub const SC_FULLSCREEN_TOGGLE: Str = Str::new("全屏预览", "Fullscreen preview");
    pub const SC_VOLUME_UP: Str = Str::new("音量 +", "Volume up");
    pub const SC_VOLUME_DOWN: Str = Str::new("音量 −", "Volume down");
    pub const SC_REPLAY_CUE: Str = Str::new("重播当前条", "Replay current cue");

    pub const SC_CUE_EDIT: Str = Str::new("编辑所选条目", "Edit selected cue");
    pub const SC_CUE_DELETE: Str = Str::new("删除所选条目", "Delete selected cues");
    pub const SC_CUE_COPY: Str = Str::new("复制所选正文", "Copy selected text");
    pub const SC_CUE_MERGE: Str = Str::new("合并所选条目", "Merge selected cues");
    pub const SC_CUE_SPLIT_EDIT: Str = Str::new("在正文光标处分割", "Split at text cursor");
    pub const SC_CUE_CONTINUE_PREV: Str = Str::new("提交并编辑上一条", "Commit and edit previous");
    pub const SC_CUE_CONTINUE_NEXT: Str = Str::new("提交并编辑下一条", "Commit and edit next");
    pub const SC_NEXT_QUALITY_ISSUE: Str = Str::new("下一条质量问题", "Next quality issue");

    pub const SC_ALIGN_START: Str = Str::new("对齐起点到播放头", "Align start to playhead");
    pub const SC_ALIGN_END: Str = Str::new("对齐终点到播放头", "Align end to playhead");
    pub const SC_SPLIT_AT_PLAYHEAD: Str = Str::new("在播放头处分割", "Split at playhead");
    pub const SC_OFFSET_PANEL: Str = Str::new("时间偏移面板", "Time offset panel");

    pub const SC_SELECT_PREV: Str = Str::new("上一条", "Previous cue");
    pub const SC_SELECT_NEXT: Str = Str::new("下一条", "Next cue");
    pub const SC_EXTEND_PREV: Str = Str::new("向上扩选", "Extend selection up");
    pub const SC_EXTEND_NEXT: Str = Str::new("向下扩选", "Extend selection down");
    pub const SC_SELECT_TO_START: Str = Str::new("选到开头", "Select to start");
    pub const SC_SELECT_TO_END: Str = Str::new("选到结尾", "Select to end");
    pub const SC_SHORTCUTS_TOGGLE: Str = Str::new("快捷键一览", "Keyboard shortcuts");

    pub const SC_SHEET_TITLE: Str = Str::new("快捷键", "Keyboard shortcuts");
    pub const SC_SHEET_CLOSE: Str = Str::new("关闭", "Close");
    pub const SC_SHEET_ALL: Str = Str::new("全部", "All");
    pub const SC_SHEET_CANCEL: Str = Str::new("取消", "Cancel");
    pub const SC_SHEET_SAVE: Str = Str::new("保存", "Save");
    pub const SC_SHEET_CUSTOMIZED: Str = Str::new("已自定义", "Customized");

    pub const S_TAB_SHORTCUTS: Str = Str::new("快捷键", "Shortcuts");
    pub const S_SHORTCUTS_MANAGE: Str = Str::new("自定义…", "Customize…");
    pub const S_SHORTCUTS_HINT: Str = Str::new(
        "点键盘键位反查功能 · 悬停命令高亮按键 · 点「保存」生效",
        "Click keys to filter · Hover rows to highlight · Save to apply",
    );
    pub const SC_KB_SEARCH_PH: Str = Str::new("搜索功能或按键…", "Search action or key…");
    pub const SC_KB_LEGEND_ACTIVE: Str = Str::new("当前高亮", "Highlighted");
    pub const SC_KB_LEGEND_FREE: Str = Str::new("空闲键", "Free");
    pub const SC_KB_LEGEND_FILTER: Str = Str::new("筛选中", "Filtered");
    pub const SC_KB_FILTER_CLEAR: Str = Str::new("清除筛选", "Clear filter");
    pub const SC_KB_EMPTY_SEARCH: Str = Str::new("没有匹配的快捷键", "No matching shortcuts");
    pub const SC_KB_FREE_TIP: Str = Str::new("未绑定快捷键", "No shortcut bound");
    pub const SC_KB_RECORD_TIP: Str = Str::new(
        "录制中：直接按键盘或点击上方空闲键",
        "Recording: press a key or click a key above",
    );
    pub const SC_GROUP_MOUSE: Str = Str::new("鼠标与滚轮", "Mouse & Wheel");
    pub const SC_MOUSE_ZOOM_TIMELINE: Str = Str::new("放大 / 缩小时间轴", "Zoom timeline in / out");
    pub const SC_MOUSE_ZOOM_GESTURE: Str = Str::new(
        "{mod}滚轮上/下 · 中键上下拖",
        "{mod}Scroll Up/Down · Middle-drag vertical",
    );
    pub const SC_MOUSE_PAN_TIMELINE: Str = Str::new("平移时间轴", "Pan timeline");
    pub const SC_MOUSE_PAN_GESTURE: Str =
        Str::new("滚轮 · 中键左右拖", "Scroll · Middle-drag horizontal");
    pub const SC_MOUSE_SNAP_BYPASS: Str = Str::new("临时关闭磁吸对齐", "Temporarily bypass snap");
    pub const SC_MOUSE_SNAP_GESTURE: Str =
        Str::new("按住 Alt 拖动字幕块", "Hold Alt while dragging cue");
    pub const SC_MOUSE_WAVE_HEIGHT: Str = Str::new("调整波形高度", "Resize waveform height");
    pub const SC_MOUSE_WAVE_GESTURE: Str = Str::new(
        "拖动分隔线 · 双击恢复默认",
        "Drag divider · Double-click to reset",
    );
    pub const SC_MOUSE_SPEED: Str = Str::new("调整播放倍速", "Adjust playback speed");
    pub const SC_MOUSE_SPEED_GESTURE: Str = Str::new("倍速按钮上滚轮", "Scroll on speed button");
    pub const SC_MOUSE_VOLUME: Str = Str::new("调整音量", "Adjust volume");
    pub const SC_MOUSE_VOLUME_GESTURE: Str = Str::new("音量按钮上滚轮", "Scroll on volume button");
    pub const SC_MOUSE_CUE_EDIT: Str = Str::new("字幕块编辑 / 菜单", "Edit cue / context menu");
    pub const SC_MOUSE_CUE_GESTURE: Str = Str::new(
        "双击字幕块编辑 · 右键菜单",
        "Double-click to edit · Right-click menu",
    );
    pub const S_SHORTCUTS_RESET_ALL: Str = Str::new("恢复全部默认", "Reset all");
    pub const S_SHORTCUTS_RESET_ONE: Str = Str::new("恢复默认", "Reset to default");
    pub const S_SHORTCUTS_RECORDING: Str = Str::new("请按键…", "Press key…");
}

/// 键盘透视图反查芯片标签。
pub(crate) fn sc_kb_filter_chip(key_label: &str, lang: UiLang) -> String {
    match lang {
        UiLang::Zh => format!("键位：{key_label}"),
        UiLang::En => format!("Key: {key_label}"),
    }
}

/// 键盘透视图筛选某空闲键时的空状态文案。
pub(crate) fn sc_kb_empty_key(key_label: &str, lang: UiLang) -> String {
    match lang {
        UiLang::Zh => {
            format!("「{key_label}」暂未绑定任何快捷键，可点击列表键帽录制后直接点选此键")
        }
        UiLang::En => format!(
            "Nothing is bound to {key_label} — click a row keycap to record, then click this key"
        ),
    }
}

/// 键盘图例里已绑定键位数量。
pub(crate) fn sc_kb_bound_legend(count: usize, lang: UiLang) -> String {
    match lang {
        UiLang::Zh => format!("已绑定 {count} 键"),
        UiLang::En => format!("{count} keys bound"),
    }
}

/// 快捷键弹窗底栏状态文案：展示未保存改动数或总数。
pub(crate) fn sc_sheet_status(dirty_count: usize, total: usize, lang: UiLang) -> String {
    if dirty_count == 0 {
        match lang {
            UiLang::Zh => format!("共 {total} 项"),
            UiLang::En => format!("{total} shortcuts"),
        }
    } else {
        match lang {
            UiLang::Zh => format!("已修改 {dirty_count} 项，尚未保存"),
            UiLang::En => {
                if dirty_count == 1 {
                    "1 unsaved change".to_owned()
                } else {
                    format!("{dirty_count} unsaved changes")
                }
            }
        }
    }
}

/// 设置页「快捷键」入口行的说明：显示自定义数量与全局唤起键位。
pub(crate) fn sc_settings_summary(count: usize, chord: &str, lang: UiLang) -> String {
    if count == 0 {
        match lang {
            UiLang::Zh => format!("查看并自定义键盘快捷键（按 {chord} 或 F1 打开）"),
            UiLang::En => format!("View and customize shortcuts ({chord} or F1)"),
        }
    } else {
        match lang {
            UiLang::Zh => format!("已自定义 {count} 项（按 {chord} 或 F1 打开）"),
            UiLang::En => format!("{count} customized ({chord} or F1)"),
        }
    }
}

/// 正文编辑提示跟随自定义分割快捷键。
pub(crate) fn se_editing_hint(split: &str, commit: &str, lang: UiLang) -> String {
    match lang {
        UiLang::Zh => format!("{split} 分割 · Shift+Enter 换行 · {commit} 确认 · Esc 取消"),
        UiLang::En => format!("{split} split · Shift+Enter newline · {commit} apply · Esc cancel"),
    }
}

/// 「在光标处分割编辑」按钮的 tooltip：主文案来自双语表，键位来自 keymap。
pub(crate) fn se_split_at_cursor_tip(chord: &str, lang: UiLang) -> String {
    let label = L::SE_SPLIT_AT_CURSOR_TIP.get(lang);
    match lang {
        UiLang::Zh => format!("{label}（{chord}）"),
        UiLang::En => format!("{label} ({chord})"),
    }
}

/// 设置页录制快捷键时的校验错误文案。
pub(crate) fn sc_problem(problem: crate::keymap::OverrideProblem, lang: UiLang) -> &'static str {
    use crate::keymap::OverrideProblem;
    match problem {
        OverrideProblem::Invalid => match lang {
            UiLang::Zh => "无法识别该按键",
            UiLang::En => "Unrecognized key",
        },
        OverrideProblem::NotEditable => match lang {
            UiLang::Zh => "该快捷键不可自定义",
            UiLang::En => "This shortcut cannot be customized",
        },
        OverrideProblem::ReservedKey => match lang {
            UiLang::Zh => "该快捷键已被应用固定快捷键或系统保留，不能绑定",
            UiLang::En => "That shortcut is reserved by a fixed app shortcut or the system",
        },
        OverrideProblem::StealsTextInput => match lang {
            UiLang::Zh => "该快捷键会抢走文字输入，请加上 Ctrl/Cmd 或 Alt",
            UiLang::En => "That shortcut would steal text input — add Ctrl/Cmd or Alt",
        },
    }
}

/// 设置页录制快捷键时的冲突文案。
pub(crate) fn sc_conflict(with: &str, chord: &str, lang: UiLang) -> String {
    match lang {
        UiLang::Zh => format!("与「{with}」冲突（{chord}）"),
        UiLang::En => format!("Conflicts with \"{with}\" ({chord})"),
    }
}

pub fn history_day_label(day: &str) -> String {
    let today = crate::history::today();
    if day == today {
        return match ui_lang() {
            UiLang::Zh => "今天".into(),
            UiLang::En => "Today".into(),
        };
    }
    let yesterday = oneasr_core::stats::shift_days(&today, -1).unwrap_or_default();
    if day == yesterday {
        return match ui_lang() {
            UiLang::Zh => "昨天".into(),
            UiLang::En => "Yesterday".into(),
        };
    }
    day.get(5..).unwrap_or(day).to_owned()
}

pub fn history_day_count(count: usize) -> String {
    history_day_count_in(ui_lang(), count)
}

pub fn history_day_count_in(lang: UiLang, count: usize) -> String {
    match lang {
        UiLang::Zh => format!("{count} 条"),
        UiLang::En => format!("{count} items"),
    }
}

pub fn dirty_script_object_in(lang: UiLang, name: &str) -> String {
    match lang {
        UiLang::Zh => format!("{name}（文稿）"),
        UiLang::En => format!("{name} (script)"),
    }
}

pub fn dirty_script_status_in(lang: UiLang, name: &str) -> String {
    match lang {
        UiLang::Zh => format!("文稿：{name} 未保存"),
        UiLang::En => format!("Script: {name} unsaved"),
    }
}

pub fn dirty_settings_in(lang: UiLang) -> String {
    L::DIRTY_SETTINGS.get(lang).to_owned()
}
pub fn dirty_hotwords_in(lang: UiLang) -> String {
    L::DIRTY_HOTWORDS.get(lang).to_owned()
}

pub fn dirty_count_in(lang: UiLang, n: usize) -> String {
    match lang {
        UiLang::Zh => format!("{n} 处有未保存的改动"),
        UiLang::En if n == 1 => "1 unsaved change".to_owned(),
        UiLang::En => format!("{n} unsaved changes"),
    }
}

pub fn quit_body_in(lang: UiLang, parts: &[String], running: bool) -> String {
    let mut out = String::new();
    if !parts.is_empty() {
        out.push_str(L::QUIT_UNSAVED_BODY.get(lang));
        out.push_str(&parts.join(match lang {
            UiLang::Zh => "、",
            UiLang::En => ", ",
        }));
        out.push('\n');
    }
    if running {
        out.push_str(L::QUIT_RUNNING_BODY.get(lang));
    }
    out
}

pub fn queue_blocked(reason: &str) -> String {
    queue_blocked_in(ui_lang(), reason)
}

pub fn queue_blocked_in(lang: UiLang, reason: &str) -> String {
    if is_model_reason(reason) {
        let short = short_reason_in(lang, reason);
        return match lang {
            UiLang::Zh => format!("模型还没就绪（{short}）。先选择目录或下载模型，再开始。"),
            UiLang::En => {
                format!(
                    "Models are not ready ({short}). Choose a folder or download weights first."
                )
            }
        };
    }
    short_reason_in(lang, reason)
}

pub fn saved_all(n: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("{} {n} 项", t(L::SAVED_ALL)),
        UiLang::En if n == 1 => format!("{} 1 item", t(L::SAVED_ALL)),
        UiLang::En => format!("{} {n} items", t(L::SAVED_ALL)),
    }
}

pub fn hotword_delete_body(name: &str, n: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("词组「{name}」（{n} 个词）会被删除；保存热词后生效。"),
        UiLang::En => {
            format!("Group \"{name}\" ({n} words) will be deleted; save hotwords to apply.")
        }
    }
}

/// 源文件不可用拦截文案（带任务名，供行 tooltip / 启动拦截通知 / 出队失败错误共用）。
pub fn source_unavailable_in(lang: UiLang, label: &str, name: &str) -> String {
    match lang {
        UiLang::Zh => format!("{label}：{name}"),
        UiLang::En => format!("{label}: {name}"),
    }
}

pub fn is_model_reason(reason: &str) -> bool {
    if reason.starts_with(L::SOURCE_MISSING.zh)
        || reason.starts_with(L::SOURCE_INACCESSIBLE.zh)
        || reason.starts_with(L::SOURCE_MISSING.en)
        || reason.starts_with(L::SOURCE_INACCESSIBLE.en)
    {
        return false;
    }
    let lower = reason.to_ascii_lowercase();
    // 语言/热词拦截文案里也会提到「模型」，但它们不是模型没就绪。
    if reason.contains("支持的语种")
        || lower.contains("not supported by")
        || reason.contains("热词组")
        || lower.contains("hotword group")
    {
        return false;
    }
    reason.contains("模型")
        || reason.contains("权重")
        || lower.contains("model folder")
        || lower.contains("model files")
        || lower.contains("alignment model")
        || lower.contains(".nemo weights")
}

#[cfg(test)]
pub fn engine_reason(reason: &str) -> &'static str {
    engine_reason_in(ui_lang(), reason)
}

/// 热词模型提示条：模型名统一取 ModelId 的展示标签（与模型卡一致为 SenseVoice）。
pub fn engine_reason_in(lang: UiLang, reason: &str) -> &'static str {
    let lower = reason.to_ascii_lowercase();
    if reason.contains("不完整")
        || reason.contains("缺少")
        || lower.contains("incomplete")
        || lower.contains("(missing)")
        || lower.contains("several .nemo weights")
    {
        L::ENGINE_MODEL_PARTIAL.get(lang)
    } else if reason.contains("不存在")
        || lower.contains("not found")
        || lower.contains("no .nemo weights")
    {
        L::ENGINE_NO_MODEL.get(lang)
    } else {
        L::ENGINE_NOT_READY.get(lang)
    }
}

pub fn short_reason_in(lang: UiLang, reason: &str) -> String {
    if is_model_reason(reason) {
        engine_reason_in(lang, reason).to_owned()
    } else {
        reason.to_owned()
    }
}

pub fn engine_switch_hint(lang: UiLang, label: &str) -> String {
    match lang {
        UiLang::Zh => format!("{}：{label}", L::ENGINE_SWITCH.get(UiLang::Zh)),
        UiLang::En => format!("{}: {label}", L::ENGINE_SWITCH.get(UiLang::En)),
    }
}

pub fn engine_chip_hint(lang: UiLang, config: &str, resident: bool) -> String {
    let base = engine_switch_hint(lang, config);
    if resident {
        format!("{base} · {}", L::ENGINE_RESIDENT_TIP.get(lang))
    } else {
        base
    }
}

pub fn score_tenths(tenths: u8) -> String {
    format!("{}.{}", tenths / 10, tenths % 10)
}

pub fn status_running_in(lang: UiLang, current: usize, total: usize) -> String {
    match lang {
        UiLang::Zh => format!("进行中 {current}/{total}"),
        UiLang::En => format!("Working {current}/{total}"),
    }
}

pub fn status_running(current: usize, total: usize) -> String {
    status_running_in(ui_lang(), current, total)
}

/// 剩余时间文案：0s（阶段收尾）返回 None，由界面只显示当前阶段，不提前宣布完成；
/// 1–89s 按秒、>=90s 按分钟四舍五入（90s 恰是 1 与 2 分钟的中点）。
pub fn remaining_in(lang: UiLang, remaining: std::time::Duration) -> Option<String> {
    let secs = remaining.as_secs();
    if secs == 0 {
        return None;
    }
    let text = if secs < 90 {
        match lang {
            UiLang::Zh => format!("剩余约 {secs} 秒"),
            UiLang::En => format!("~{secs}s left"),
        }
    } else {
        let mins = (secs + 30) / 60;
        match lang {
            UiLang::Zh => format!("剩余约 {mins} 分钟"),
            UiLang::En => format!("~{mins} min left"),
        }
    };
    Some(text)
}

/// 阶段进度暂不可测时的说明：加载模型阶段给出首载耗时提示，其余阶段说明尚不可测。
pub(crate) fn indeterminate_hint_in(stage_key: &str, lang: UiLang) -> String {
    if matches!(stage_key, "loading_asr" | "loading_aligner") {
        L::MODEL_LOADING_HINT.get(lang).to_owned()
    } else {
        L::STAGE_INDETERMINATE_HINT.get(lang).to_owned()
    }
}

pub fn update_current(version: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("{} {version}", t(L::UPDATE_CURRENT)),
        UiLang::En => format!("{} {version}", t(L::UPDATE_CURRENT)),
    }
}

pub fn update_latest(version: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("{} · {}", t(L::UPDATE_LATEST), version),
        UiLang::En => format!("{} · {}", t(L::UPDATE_LATEST), version),
    }
}

pub fn update_available(tag: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("{} {}", t(L::UPDATE_AVAILABLE), tag),
        UiLang::En => format!("{} {}", t(L::UPDATE_AVAILABLE), tag),
    }
}

pub fn update_download(tag: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("下载 {tag}"),
        UiLang::En => format!("Download {tag}"),
    }
}

pub fn update_failed(reason: &oneasr_core::update::UpdateError, lang: UiLang) -> String {
    use oneasr_core::update::UpdateError;
    let detail = match (lang, reason) {
        (UiLang::Zh, UpdateError::Network) => "网络不可用或超时",
        (UiLang::Zh, UpdateError::RateLimited) => "请求过于频繁，稍后再试",
        (UiLang::Zh, UpdateError::Http(code)) => &format!("GitHub 返回 {code}"),
        (UiLang::Zh, UpdateError::BadResponse) => "GitHub 的响应格式不对",
        (UiLang::En, UpdateError::Network) => "network unavailable or timed out",
        (UiLang::En, UpdateError::RateLimited) => "too many requests, try again later",
        (UiLang::En, UpdateError::Http(code)) => &format!("GitHub returned {code}"),
        (UiLang::En, UpdateError::BadResponse) => "unexpected response from GitHub",
    };
    match lang {
        UiLang::Zh => format!("{}：{detail}", t(L::UPDATE_FAILED)),
        UiLang::En => format!("{}: {detail}", t(L::UPDATE_FAILED)),
    }
}

pub fn script_lines_in(lang: UiLang, lines: usize) -> String {
    match lang {
        UiLang::Zh => format!("{lines} 行"),
        UiLang::En if lines == 1 => "1 line".to_owned(),
        UiLang::En => format!("{lines} lines"),
    }
}

pub fn source_language_label(id: &str, ui: UiLang) -> String {
    if oneasr_core::lang::is_auto_language(id) {
        return L::LANG_AUTO_LABEL.get(ui).to_owned();
    }
    let Some(language) = oneasr_core::lang::source_language_by_id(id) else {
        return id.to_owned();
    };
    language.display.get(ui).to_owned()
}

pub fn source_language_short(id: &str, ui: UiLang) -> String {
    if oneasr_core::lang::is_auto_language(id) {
        return L::LANG_AUTO_SHORT.get(ui).to_owned();
    }
    let Some(language) = oneasr_core::lang::source_language_by_id(id) else {
        return id.to_uppercase();
    };
    match ui {
        UiLang::Zh => language.short.to_owned(),
        UiLang::En => language.id.to_uppercase(),
    }
}

pub fn queue_language(label: &str, ui: UiLang) -> String {
    match ui {
        UiLang::Zh => format!("{}：{label}（点开选择）", L::QUEUE_LANG.get(ui)),
        UiLang::En => format!("{}: {label} (open to choose)", L::QUEUE_LANG.get(ui)),
    }
}

pub fn queue_language_unsupported(label: &str, ui: UiLang) -> String {
    format!("{label} · {}", L::QUEUE_LANG_UNSUPPORTED.get(ui))
}

pub fn lang_picker_more(count: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("更多 (+{count})"),
        UiLang::En => format!("More (+{count})"),
    }
}

pub fn applied_to_all(n: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("已套用到 {n} 行"),
        UiLang::En if n == 1 => "Applied to 1 row".to_owned(),
        UiLang::En => format!("Applied to {n} rows"),
    }
}

pub fn applied_to_selected_in(lang: UiLang, n: usize) -> String {
    match lang {
        UiLang::Zh => format!("已应用到 {n} 个任务"),
        UiLang::En if n == 1 => "Applied to 1 task".to_owned(),
        UiLang::En => format!("Applied to {n} tasks"),
    }
}

pub fn applied_to_selected(n: usize) -> String {
    applied_to_selected_in(ui_lang(), n)
}

pub fn font_downloading_tip_in(lang: UiLang, percent: u32) -> String {
    match lang {
        UiLang::Zh => format!("下载中 {percent}% · 点击取消"),
        UiLang::En => format!("Downloading {percent}% · Click to cancel"),
    }
}

pub fn font_retry_tip_in(lang: UiLang, reason: &str) -> String {
    match lang {
        UiLang::Zh => format!("下载失败：{reason} · 点击重试"),
        UiLang::En => format!("Download failed: {reason} · Click to retry"),
    }
}

pub fn selected_count_in(lang: UiLang, n: usize) -> String {
    match lang {
        UiLang::Zh => format!("已选 {n} 项"),
        UiLang::En => format!("{n} selected"),
    }
}

pub fn selected_tasks_title_in(lang: UiLang, n: usize) -> String {
    match lang {
        UiLang::Zh => format!("已选择 {n} 项任务"),
        UiLang::En if n == 1 => "1 task selected".to_owned(),
        UiLang::En => format!("{n} tasks selected"),
    }
}

pub fn start_selected_in(lang: UiLang, n: usize) -> String {
    match lang {
        UiLang::Zh => format!("开始所选 ({n})"),
        UiLang::En => format!("Start selected ({n})"),
    }
}

pub fn stop_selected_in(lang: UiLang, n: usize) -> String {
    match lang {
        UiLang::Zh => format!("停止所选 ({n})"),
        UiLang::En => format!("Stop selected ({n})"),
    }
}

pub fn remove_selected_in(lang: UiLang, n: usize) -> String {
    match lang {
        UiLang::Zh => format!("删除所选 ({n})"),
        UiLang::En => format!("Remove selected ({n})"),
    }
}

pub fn export_selected_in(lang: UiLang, n: usize) -> String {
    match lang {
        UiLang::Zh => format!("导出所选 ({n})"),
        UiLang::En => format!("Export selected ({n})"),
    }
}

pub fn delete_selected_in(lang: UiLang, n: usize) -> String {
    match lang {
        UiLang::Zh => format!("删除所选 ({n})"),
        UiLang::En => format!("Delete selected ({n})"),
    }
}

pub fn rows_removed_undo_in(lang: UiLang, n: usize) -> String {
    if n <= 1 {
        return L::ROW_REMOVED.get(lang).to_owned();
    }
    match lang {
        UiLang::Zh => format!("已删除 {n} 行，可以撤销"),
        UiLang::En => format!("Removed {n} rows, undo is available"),
    }
}

pub fn cleared_undo_in(lang: UiLang, n: usize) -> String {
    match lang {
        UiLang::Zh => format!("已清空 {n} 个任务"),
        UiLang::En if n == 1 => "Cleared 1 task".to_owned(),
        UiLang::En => format!("Cleared {n} tasks"),
    }
}

pub fn log_clear_failed(reason: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("日志清空失败：{reason}"),
        UiLang::En => format!("Could not clear the log: {reason}"),
    }
}

pub fn transcript_cue_mismatch(lines: usize, cues: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("行数与时间轴对不上（{lines} 行 / {cues} 条），先重新读取再改"),
        UiLang::En => format!(
            "Line count no longer matches the timings ({lines} lines / {cues} cues); reload first"
        ),
    }
}

pub fn script_save_blocked(reason: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("文稿保存失败，任务未开始：{reason}"),
        UiLang::En => format!("Could not save the script, so the task did not start: {reason}"),
    }
}

pub fn transcript_save_failed(reason: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("文稿保存失败：{reason}"),
        UiLang::En => format!("Could not save the script: {reason}"),
    }
}

pub fn history_selection_title(lang: UiLang, n: usize) -> String {
    match lang {
        UiLang::Zh => format!("已选 {n} 条记录"),
        UiLang::En => format!("{n} records selected"),
    }
}

pub fn history_selected(n: usize) -> String {
    history_selected_in(ui_lang(), n)
}

pub fn history_selected_in(lang: UiLang, n: usize) -> String {
    match lang {
        UiLang::Zh => format!("已选 {n} 条"),
        UiLang::En => format!("{n} selected"),
    }
}

/// 历史页底栏/工具条共用的过滤结果计数：可见条数在前，有勾选时附选中数。
pub fn history_filter_summary_in(lang: UiLang, visible: usize, selected: usize) -> String {
    let mut summary = history_day_count_in(lang, visible);
    if selected > 0 {
        summary.push_str(" · ");
        summary.push_str(&history_selected_in(lang, selected));
    }
    summary
}

pub fn history_exported(written: usize, skipped: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("已导出 {written} 个文件（跳过 {skipped} 个）"),
        UiLang::En => format!("Exported {written} files ({skipped} skipped)"),
    }
}

pub fn history_delete_title(n: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("删除 {n} 条历史？"),
        UiLang::En => format!("Delete {n} history entries?"),
    }
}

pub fn history_deleted(n: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("已删除 {n} 条历史"),
        UiLang::En => format!("Removed {n} history entries"),
    }
}

pub fn hotword_rename_tip(name: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("{name}（当前组，点一下改名）"),
        UiLang::En => format!("{name} (current group; click the name to rename)"),
    }
}

pub fn hotword_group_words(name: &str, n: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("{name} · {n} 个词"),
        UiLang::En if n == 1 => format!("{name} · 1 word"),
        UiLang::En => format!("{name} · {n} words"),
    }
}

pub fn hotword_delete(word: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("删除热词 {word}"),
        UiLang::En => format!("Delete hotword {word}"),
    }
}

pub fn hotword_words_added(added: usize, skipped: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("已加 {added} 个词，跳过 {skipped} 个重复项（记得保存）"),
        UiLang::En if added == 1 && skipped == 1 => {
            "Added 1 word, skipped 1 duplicate (save to apply)".to_owned()
        }
        UiLang::En if added == 1 => {
            format!("Added 1 word, skipped {skipped} duplicates (save to apply)")
        }
        UiLang::En if skipped == 1 => {
            format!("Added {added} words, skipped 1 duplicate (save to apply)")
        }
        UiLang::En => format!("Added {added} words, skipped {skipped} duplicates (save to apply)"),
    }
}

pub fn hotword_default_group(n: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("组 {n}"),
        UiLang::En => format!("Group {n}"),
    }
}

pub fn script_paired(n: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("已配对 {n} 份文稿"),
        UiLang::En if n == 1 => "1 script paired".to_owned(),
        UiLang::En => format!("{n} scripts paired"),
    }
}

pub fn tasks_added(n: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("已加入 {n} 个任务"),
        UiLang::En if n == 1 => "1 task added".to_owned(),
        UiLang::En => format!("{n} tasks added"),
    }
}

pub fn queue_position(position: usize, total: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("第 {position} 个 / 共 {total} 个"),
        UiLang::En => format!("Task {position} of {total}"),
    }
}

pub fn queue_summary_in(lang: UiLang, summary: &crate::app::PageTaskSummary) -> String {
    let crate::app::PageTaskSummary {
        total,
        pending,
        queued,
        running,
        done,
        error,
    } = *summary;
    let parts: Vec<String> = match lang {
        UiLang::Zh => {
            let mut v = vec![format!("{total} 个任务")];
            if pending > 0 {
                v.push(format!("{pending} 待处理"));
            }
            if queued > 0 {
                v.push(format!("{queued} 排队中"));
            }
            if running > 0 {
                v.push(format!("{running} 进行中"));
            }
            if done > 0 {
                v.push(format!("{done} 完成"));
            }
            if error > 0 {
                v.push(format!("{error} 失败"));
            }
            v
        }
        UiLang::En => {
            let mut v = vec![if total == 1 {
                "1 task".to_owned()
            } else {
                format!("{total} tasks")
            }];
            if pending > 0 {
                v.push(format!("{pending} pending"));
            }
            if queued > 0 {
                v.push(format!("{queued} queued"));
            }
            if running > 0 {
                v.push(format!("{running} running"));
            }
            if done > 0 {
                v.push(format!("{done} done"));
            }
            if error > 0 {
                v.push(format!("{error} failed"));
            }
            v
        }
    };
    parts.join(" · ")
}

pub fn start_failed(err: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("启动失败：{err}"),
        UiLang::En => format!("Failed to start: {err}"),
    }
}

pub fn model_download_done(label: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("{label} 下载完成"),
        UiLang::En => format!("{label} downloaded"),
    }
}

pub fn models_default_set(id: oneasr_core::ModelId, adjusted: Option<&str>, ui: UiLang) -> String {
    let label = id.label(ui);
    let Some(lang_id) = adjusted else {
        return match ui {
            UiLang::Zh => format!("默认模型已切到 {label}"),
            UiLang::En => format!("Default model switched to {label}"),
        };
    };
    let lang_label = source_language_label(lang_id, ui);
    match ui {
        UiLang::Zh => format!("默认模型已切到 {label}，默认语言已同步为 {lang_label}"),
        UiLang::En => {
            format!("Default model switched to {label}; default language adjusted to {lang_label}")
        }
    }
}

pub fn models_lang_adjusted(lang_id: &str, ui: UiLang) -> String {
    let lang_label = source_language_label(lang_id, ui);
    match ui {
        UiLang::Zh => format!("当前模型组合不支持原默认语言，已同步为 {lang_label}"),
        UiLang::En => format!("Default language adjusted to {lang_label} for the active models"),
    }
}

pub fn models_downloading(percent: u32) -> String {
    match ui_lang() {
        UiLang::Zh => format!("下载中 {percent}%"),
        UiLang::En => format!("Downloading {percent}%"),
    }
}

pub fn models_ready_summary(ready: usize, total: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("已就绪 {ready} / {total}"),
        UiLang::En => format!("{ready} of {total} ready"),
    }
}

/// 空队列预检胶囊里点明「缺的是谁」：内置时间轴与转写同模型时只写一次。
#[allow(clippy::too_many_arguments)]
pub(crate) fn queue_readiness_missing_in(
    lang: UiLang,
    asr_label: &str,
    asr_ready: bool,
    asr_reason: Option<&str>,
    align_label: &str,
    align_ready: bool,
    align_skipped: bool,
    align_reason: Option<&str>,
) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    if !asr_ready {
        parts.push(format!(
            "{asr_label} · {}",
            engine_reason_in(lang, asr_reason.unwrap_or(""))
        ));
    }
    if !align_ready && !align_skipped && (asr_ready || align_label != asr_label) {
        parts.push(format!(
            "{align_label} · {}",
            engine_reason_in(lang, align_reason.unwrap_or(""))
        ));
    }
    if parts.is_empty() {
        return None;
    }
    Some(match lang {
        UiLang::Zh => format!("缺少：{}", parts.join("、")),
        UiLang::En => format!("Missing: {}", parts.join(", ")),
    })
}

pub fn models_download_tip(size: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("下载 · {size}"),
        UiLang::En => format!("Download · {size}"),
    }
}

pub fn models_card_action(lang: UiLang, name: &str, active: bool) -> String {
    match (lang, active) {
        (UiLang::Zh, false) => format!("设为默认：{name}"),
        (UiLang::Zh, true) => format!("{name}（当前默认）"),
        (UiLang::En, false) => format!("Set as default: {name}"),
        (UiLang::En, true) => format!("{name} (current default)"),
    }
}

pub fn setup_download_models(size: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("下载模型（共 {size}）"),
        UiLang::En => format!("Download models ({size})"),
    }
}

/// 规格切换的标题：Qwen 是「使用 int8 版」，Cohere 是「使用 Nano 版」。
/// 版本规格在界面上的标签：内部 tag 是 int8，页面展示一律写作「量化」。
pub fn variant_display_tag(variant: ModelId, lang: UiLang) -> &'static str {
    match variant {
        ModelId::Qwen3Asr06BInt8
        | ModelId::Qwen3Asr17BInt8
        | ModelId::CohereTranscribe2BInt8
        | ModelId::CohereTranscribeNanoInt8 => match lang {
            UiLang::Zh => "量化",
            UiLang::En => "Quantized",
        },
        _ => variant.variant_tag().unwrap_or_default(),
    }
}

/// 界面简写名：量化版的描述词按界面语言拼（中文「量化」，英文「Quantized」），
/// 其余模型与 core 的短标签一致（专有名词跨语言同形）。
pub fn short_label_in(id: ModelId, lang: UiLang) -> String {
    match id {
        ModelId::Qwen3Asr06BInt8
        | ModelId::Qwen3Asr17BInt8
        | ModelId::CohereTranscribe2BInt8
        | ModelId::CohereTranscribeNanoInt8 => {
            let base = id.asr_base().short_label();
            match lang {
                UiLang::Zh => format!("{base} 量化"),
                UiLang::En => format!("{base} Quantized"),
            }
        }
        _ => id.short_label().to_owned(),
    }
}

pub fn short_label(id: ModelId) -> String {
    short_label_in(id, ui_lang())
}

/// 规格切换的标题：Qwen 与 Cohere 共用「使用量化版」。
pub fn setup_variant_label(variant: ModelId) -> String {
    match (variant, ui_lang()) {
        (
            ModelId::Qwen3Asr06BInt8
            | ModelId::Qwen3Asr17BInt8
            | ModelId::CohereTranscribe2BInt8
            | ModelId::CohereTranscribeNanoInt8,
            UiLang::Zh,
        ) => "使用量化版".to_owned(),
        (
            ModelId::Qwen3Asr06BInt8
            | ModelId::Qwen3Asr17BInt8
            | ModelId::CohereTranscribe2BInt8
            | ModelId::CohereTranscribeNanoInt8,
            UiLang::En,
        ) => "Use quantized".to_owned(),
        (_, UiLang::Zh) => format!("使用 {} 版", variant.variant_tag().unwrap_or_default()),
        (_, UiLang::En) => format!("Use {}", variant.variant_tag().unwrap_or_default()),
    }
}

/// 规格切换的提示：只写有依据的体积与显存说明，不承诺「精度不变」。
pub fn setup_variant_hint(lang: UiLang) -> &'static str {
    match lang {
        UiLang::Zh => "下载体积更小、通常显存占用更低",
        UiLang::En => "Smaller download, usually lower VRAM",
    }
}

/// 向导总结页提示仍缺多少个模型。
pub fn setup_done_missing_count(lang: UiLang, n: usize) -> String {
    match lang {
        UiLang::Zh => format!("缺少 {n} 个模型"),
        UiLang::En => {
            if n == 1 {
                "1 model missing".to_owned()
            } else {
                format!("{n} models missing")
            }
        }
    }
}

pub fn format_size(bytes: u64) -> String {
    if bytes >= 1_000_000_000 {
        format!("{:.1} GB", bytes as f64 / 1_000_000_000.0)
    } else {
        format!("{} MB", bytes / 1_000_000)
    }
}

pub fn model_download_start(label: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("开始下载 {label}"),
        UiLang::En => format!("Downloading {label}"),
    }
}

/// 第二段是计量单位总数（按词语言是词数、按字语言是字数），与逐行计数、
/// 预算上限同口径；原始字符数只管视觉宽度，不再进这个摘要。
pub fn transcript_size(lines: usize, units: usize, char_based: bool, lang: UiLang) -> String {
    match (lang, char_based, lines, units) {
        (UiLang::Zh, true, _, _) => format!("{lines} 行 · {units} 字"),
        (UiLang::Zh, false, _, _) => format!("{lines} 行 · {units} 词"),
        (UiLang::En, true, 1, 1) => "1 line · 1 char".to_owned(),
        (UiLang::En, true, 1, _) => format!("1 line · {units} chars"),
        (UiLang::En, true, _, 1) => format!("{lines} lines · 1 char"),
        (UiLang::En, true, _, _) => format!("{lines} lines · {units} chars"),
        (UiLang::En, false, 1, 1) => "1 line · 1 word".to_owned(),
        (UiLang::En, false, 1, _) => format!("1 line · {units} words"),
        (UiLang::En, false, _, 1) => format!("{lines} lines · 1 word"),
        (UiLang::En, false, _, _) => format!("{lines} lines · {units} words"),
    }
}

pub fn transcript_rate(rate: f64, cjk: bool) -> String {
    match (ui_lang(), cjk) {
        (UiLang::Zh, true) => format!("{rate:.1} 字/秒"),
        (UiLang::Zh, false) => format!("{rate:.1} 词/秒"),
        (UiLang::En, true) => format!("{rate:.1} chars/s"),
        (UiLang::En, false) => format!("{rate:.1} words/s"),
    }
}

pub fn se_preset_delete_title(name: &str) -> String {
    se_preset_delete_title_in(ui_lang(), name)
}

pub fn se_preset_delete_title_in(lang: UiLang, name: &str) -> String {
    match lang {
        UiLang::Zh => format!("删除「{name}」？"),
        UiLang::En => format!("Delete \"{name}\"?"),
    }
}

pub fn se_volume_tooltip(muted: bool, pct: u32, mute_key: &str) -> String {
    se_volume_tooltip_in(ui_lang(), muted, pct, mute_key)
}

pub fn se_volume_tooltip_in(lang: UiLang, muted: bool, pct: u32, mute_key: &str) -> String {
    match (lang, muted) {
        (UiLang::Zh, true) => format!("取消静音 ({mute_key}) · 滚轮调音量（{pct}%）"),
        (UiLang::Zh, false) => format!("静音 ({mute_key}) · 滚轮调音量（{pct}%）"),
        (UiLang::En, true) => format!("Unmute ({mute_key}) · Scroll for volume ({pct}%)"),
        (UiLang::En, false) => format!("Mute ({mute_key}) · Scroll for volume ({pct}%)"),
    }
}

/// 工具栏字幕规模：条数 + 计量单位总数（按字语言报字、按词语言报词），
/// 与文稿匹配页的 `transcript_size` 同口径。
pub fn se_cue_summary(cues: usize, units: usize, char_based: bool) -> String {
    se_cue_summary_in(ui_lang(), cues, units, char_based)
}

pub fn se_cue_summary_in(lang: UiLang, cues: usize, units: usize, char_based: bool) -> String {
    match lang {
        UiLang::Zh if char_based => format!("{cues} 条 · {units} 字"),
        UiLang::Zh => format!("{cues} 条 · {units} 词"),
        UiLang::En => {
            let cue_word = if cues == 1 { "cue" } else { "cues" };
            let unit_word = match (char_based, units == 1) {
                (true, true) => "char",
                (true, false) => "chars",
                (false, true) => "word",
                (false, false) => "words",
            };
            format!("{cues} {cue_word} · {units} {unit_word}")
        }
    }
}

pub fn se_opened(name: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("已打开 {name}"),
        UiLang::En => format!("Opened {name}"),
    }
}

pub fn se_exported(name: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("已导出 {name}"),
        UiLang::En => format!("Exported {name}"),
    }
}

pub fn se_close_title(name: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("关闭「{name}」？"),
        UiLang::En => format!("Close \"{name}\"?"),
    }
}

pub fn se_drop_extra_subtitles(ignored: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("一次只打开第一份字幕，已忽略其余 {ignored} 份"),
        UiLang::En => format!("Only the first subtitle was opened; ignored {ignored} more"),
    }
}

pub fn se_cues_deleted(n: usize) -> String {
    let lang = ui_lang();
    match lang {
        UiLang::Zh => format!("已删除 {n} 条，可以撤销"),
        UiLang::En if n == 1 => "1 cue deleted; undo is available".to_owned(),
        UiLang::En => format!("{n} cues deleted; undo is available"),
    }
}

pub fn se_copied(n: usize) -> String {
    let lang = ui_lang();
    match lang {
        UiLang::Zh => format!("已复制 {n} 条正文"),
        UiLang::En if n == 1 => "Copied text from 1 cue".to_owned(),
        UiLang::En => format!("Copied text from {n} cues"),
    }
}

pub fn se_replaced(n: usize) -> String {
    let lang = ui_lang();
    match lang {
        UiLang::Zh => format!("已替换 {n} 处"),
        UiLang::En if n == 1 => "Replaced 1 match".to_owned(),
        UiLang::En => format!("Replaced {n} matches"),
    }
}

pub fn se_status_selection(selected: usize, total: usize, lang: UiLang) -> String {
    match lang {
        UiLang::Zh => format!("已选 {selected} / {total} 条"),
        UiLang::En => format!("{selected} of {total} cues selected"),
    }
}

pub fn se_status_range(start_ms: u64, end_ms: u64, lang: UiLang) -> String {
    let fmt = oneasr_core::subtitle::finished::format_srt_timestamp;
    match lang {
        UiLang::Zh => format!("范围 {} – {}", fmt(start_ms), fmt(end_ms)),
        UiLang::En => format!("Range {} – {}", fmt(start_ms), fmt(end_ms)),
    }
}

pub fn se_compact_time_tip(start_ms: u64, end_ms: u64, lang: UiLang) -> String {
    let fmt = oneasr_core::subtitle::finished::format_srt_timestamp;
    match lang {
        UiLang::Zh => format!(
            "开始 {} – 结束 {} · 点击编辑起止时间",
            fmt(start_ms),
            fmt(end_ms)
        ),
        UiLang::En => format!(
            "Start {} – End {} · Click to edit timing",
            fmt(start_ms),
            fmt(end_ms)
        ),
    }
}

// 旧称仍可搜索，界面只显示统一后的「分割」。
pub(crate) fn shortcut_query(query: &str) -> String {
    query.trim().to_ascii_lowercase().replace("拆分", "分割")
}

pub fn se_quality_count(n: usize, lang: UiLang) -> String {
    match lang {
        UiLang::Zh => format!("{n} 处问题"),
        UiLang::En if n == 1 => "1 issue".to_owned(),
        UiLang::En => format!("{n} issues"),
    }
}

pub fn se_local_cues(n: usize, lang: UiLang) -> String {
    match lang {
        UiLang::Zh => format!("{n} 条"),
        UiLang::En if n == 1 => "1 cue".to_owned(),
        UiLang::En => format!("{n} cues"),
    }
}

pub fn se_dirty_object_in(lang: UiLang, name: &str) -> String {
    match lang {
        UiLang::Zh => format!("{name}（字幕）"),
        UiLang::En => format!("{name} (subtitle)"),
    }
}

pub fn se_dirty_status_in(lang: UiLang, name: &str) -> String {
    match lang {
        UiLang::Zh => format!("字幕：{name} 未保存"),
        UiLang::En => format!("Subtitle: {name} unsaved"),
    }
}

/// 九宫格一格的短名。界面在渲染边界再 `t()`，单测直接 `.get(lang)`。
pub fn se_align_str(alignment: oneasr_core::subtitle::styled::AssAlignment) -> Str {
    use oneasr_core::subtitle::styled::AssAlignment as A;
    match alignment {
        A::TopLeft => L::SE_ALIGN_TOP_LEFT,
        A::TopCenter => L::SE_ALIGN_TOP,
        A::TopRight => L::SE_ALIGN_TOP_RIGHT,
        A::MiddleLeft => L::SE_ALIGN_LEFT,
        A::Center => L::SE_ALIGN_CENTER,
        A::MiddleRight => L::SE_ALIGN_RIGHT,
        A::BottomLeft => L::SE_ALIGN_BOTTOM_LEFT,
        A::BottomCenter => L::SE_ALIGN_BOTTOM,
        A::BottomRight => L::SE_ALIGN_BOTTOM_RIGHT,
    }
}

/// 预设名按稳定的预设 id 查双语表（core 里只有 id 和参数，不带文案）。
pub fn se_preset_label(id: &str) -> &'static str {
    match id {
        "box" => t(L::SE_PRESET_BOX),
        "gold" => t(L::SE_PRESET_GOLD),
        "large" => t(L::SE_PRESET_LARGE),
        "top" => t(L::SE_PRESET_TOP),
        "streaming" => t(L::SE_PRESET_STREAMING),
        "online" => t(L::SE_PRESET_ONLINE),
        "talking" => t(L::SE_PRESET_TALKING),
        "course" => t(L::SE_PRESET_COURSE),
        "news" => t(L::SE_PRESET_NEWS),
        "vlog" => t(L::SE_PRESET_VLOG),
        "karaoke" => t(L::SE_PRESET_KARAOKE),
        "cinema" => t(L::SE_PRESET_CINEMA),
        "variety" => t(L::SE_PRESET_VARIETY),
        "neon" => t(L::SE_PRESET_NEON),
        "doc" => t(L::SE_PRESET_DOC),
        "vertical" => t(L::SE_PRESET_VERTICAL),
        _ => t(L::SE_PRESET_CLASSIC),
    }
}

pub fn se_burn_progress_label(pct: Option<u32>, lang: UiLang) -> String {
    match pct {
        Some(p) => format!("{} · {p}%", L::SE_BURN_RUNNING.get(lang)),
        None => L::SE_BURN_RUNNING.get(lang).to_owned(),
    }
}

/// 压制阶段 key：作为 ETA 节流状态机 `(job, stage)` 键的 stage 分量。
pub(crate) fn burn_stage_key(phase: oneasr_core::subtitle::burn::BurnPhase) -> &'static str {
    use oneasr_core::subtitle::burn::BurnPhase;
    match phase {
        BurnPhase::Encoding => "encoding",
        BurnPhase::RetryingCpu => "retrying_cpu",
        BurnPhase::Saving => "saving",
    }
}

/// 压制阶段短文案：检查器进度区与全局底栏共用同一口径（百分比封顶 99%，
/// 回退 CPU / 保存阶段不显示假百分比）。
pub(crate) fn burn_progress_text_in(
    phase: oneasr_core::subtitle::burn::BurnPhase,
    progress: Option<f32>,
    lang: UiLang,
) -> String {
    use oneasr_core::subtitle::burn::BurnPhase;
    let pct = progress
        .filter(|_| phase == BurnPhase::Encoding)
        .map(|f| (f.clamp(0.0, 0.99) * 100.0).floor() as u32);
    match phase {
        BurnPhase::RetryingCpu => L::SE_BURN_RETRYING_CPU.get(lang).to_owned(),
        BurnPhase::Saving => L::SE_BURN_SAVING.get(lang).to_owned(),
        BurnPhase::Encoding => se_burn_progress_label(pct, lang),
    }
}

/// 压制输出校验的错误码（core 的纯函数）→ 界面短句。未知码给通用失败句。
pub fn se_burn_code(code: &str) -> &'static str {
    match code {
        "output-ext" => t(L::SE_BURN_BAD_EXT),
        "output-is-source" => t(L::SE_BURN_IS_SOURCE),
        "output-dir-missing" => t(L::SE_BURN_NO_DIR),
        _ => t(L::SE_BURN_FAILED),
    }
}

pub fn ds_preset_name_too_long_in(lang: UiLang, max: usize) -> String {
    match lang {
        UiLang::Zh => format!("预设名称不能超过 {max} 个字符"),
        UiLang::En => format!("Preset name must be {max} characters or fewer"),
    }
}

pub fn ds_preset_save_failed_in(lang: UiLang, detail: &str) -> String {
    match lang {
        UiLang::Zh => format!("{}：{detail}", L::SE_PRESET_SAVE_FAILED.get(lang)),
        UiLang::En => format!("{}: {detail}", L::SE_PRESET_SAVE_FAILED.get(lang)),
    }
}

pub fn se_bad_time(value: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("{}：{value}", t(L::SE_BAD_TIME)),
        UiLang::En => format!("{}: {value}", t(L::SE_BAD_TIME)),
    }
}

pub fn transcript_over_budget_jump(n: usize, lang: UiLang) -> String {
    match lang {
        UiLang::Zh => format!("{n} 行超长"),
        UiLang::En if n == 1 => "1 long line".into(),
        UiLang::En => format!("{n} long lines"),
    }
}
pub fn transcript_split_tip(n: u32, chars: bool, lang: UiLang) -> String {
    let unit = transcript_unit(n as usize, chars, lang);
    match lang {
        UiLang::Zh => format!("智能断句（≤{n} {unit}，仅拆长行）"),
        UiLang::En => format!("Smart split (≤{n} {unit}, wrap only)"),
    }
}
pub fn guide_readout(n: u32, over: usize, chars: bool, lang: UiLang) -> String {
    format!(
        "{n} {} · {}",
        transcript_unit(n as usize, chars, lang),
        transcript_over_budget_jump(over, lang)
    )
}
pub fn transcript_unit(units: usize, char_based: bool, lang: UiLang) -> &'static str {
    match (lang, char_based, units) {
        (UiLang::Zh, true, _) => "字",
        (UiLang::Zh, false, _) => "词",
        (UiLang::En, true, 1) => "char",
        (UiLang::En, true, _) => "chars",
        (UiLang::En, false, 1) => "word",
        (UiLang::En, false, _) => "words",
    }
}
pub fn transcript_budget_pill(target: usize, chars: bool, lang: UiLang) -> String {
    let unit = transcript_unit(target, chars, lang);
    match lang {
        UiLang::Zh => format!("每行建议 ≤ {target} {unit}"),
        UiLang::En => format!("Recommended ≤ {target} {unit} per line"),
    }
}
pub fn transcript_output_format(formats: &str, lang: UiLang) -> String {
    match lang {
        UiLang::Zh => format!("输出 {formats}"),
        UiLang::En => format!("Output: {formats}"),
    }
}
pub fn transcript_cursor_status(
    line: usize,
    units: usize,
    target: usize,
    chars: bool,
    lang: UiLang,
) -> String {
    let unit = transcript_unit(target, chars, lang);
    let over = units > target;
    match lang {
        UiLang::Zh => format!(
            "第 {line} 行 · {units} / {target} {unit}{}",
            if over { " · 超出建议" } else { "" }
        ),
        UiLang::En => format!(
            "Line {line} · {units} / {target} {unit}{}",
            if over { " · Over limit" } else { "" }
        ),
    }
}

pub fn resume_hint(stage: oneasr_core::AsrStage, done: usize, total: usize) -> String {
    format!(
        "{} {done}/{total}",
        stage.label(oneasr_core::i18n::ui_lang())
    )
}

pub fn queue_restored(tasks: usize, interrupted: usize) -> String {
    match ui_lang() {
        UiLang::Zh if interrupted > 0 => {
            format!("恢复了 {tasks} 个任务 · {interrupted} 个上次被中断")
        }
        UiLang::En if interrupted > 0 => {
            format!("{tasks} tasks restored · {interrupted} interrupted")
        }
        UiLang::Zh => format!("恢复了 {tasks} 个任务"),
        UiLang::En => format!("{tasks} tasks restored"),
    }
}

pub fn stats_low_data(days: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("今年只有 {days} 天有记录"),
        UiLang::En => format!("Only {days} active days this year"),
    }
}

pub fn batch_summary(saved: &str, total: usize, ok: usize, err: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("节省 {saved} · {total} 个任务（{ok} 成功 / {err} 失败）"),
        UiLang::En => format!("Saved {saved} · {total} tasks ({ok} ok / {err} failed)"),
    }
}

pub fn stats_day(day: &str, tasks: usize, took: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("{day} · {tasks} 个任务 · {took}"),
        UiLang::En => format!("{day} · {tasks} tasks · {took}"),
    }
}

pub fn stats_day_empty(day: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("{day} · 无任务"),
        UiLang::En => format!("{day} · no tasks"),
    }
}

pub fn stats_point(label: &str, took: &str) -> String {
    format!("{label} · {took}")
}

pub fn stats_year(year: i32) -> String {
    match ui_lang() {
        UiLang::Zh => format!("{year} 年"),
        UiLang::En => format!("{year}"),
    }
}

pub fn stats_days(n: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("{n} 天"),
        UiLang::En if n == 1 => "1 day".to_owned(),
        UiLang::En => format!("{n} days"),
    }
}

pub fn stats_best_day(day: &str, took: &str) -> String {
    format!("{day} · {took}")
}

pub fn stats_range(first_day: &str, active: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("自 {first_day} 起 · 活跃 {active} 天"),
        UiLang::En => format!("Since {first_day} · {active} active days"),
    }
}

pub fn stats_month_tick(month: usize) -> String {
    const ZH: [&str; 12] = [
        "1 月", "2 月", "3 月", "4 月", "5 月", "6 月", "7 月", "8 月", "9 月", "10 月", "11 月",
        "12 月",
    ];
    const EN: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let ix = month.clamp(1, 12) - 1;
    match ui_lang() {
        UiLang::Zh => ZH[ix].to_owned(),
        UiLang::En => EN[ix].to_owned(),
    }
}

pub fn stats_weekday(ix: usize) -> &'static str {
    const ZH: [&str; 7] = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];
    const EN: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    match ui_lang() {
        UiLang::Zh => ZH[ix.min(6)],
        UiLang::En => EN[ix.min(6)],
    }
}

pub fn stats_week_tick(ix: usize) -> &'static str {
    const ZH: [&str; 7] = ["一", "", "三", "", "五", "", ""];
    const EN: [&str; 7] = ["M", "", "W", "", "F", "", ""];
    match ui_lang() {
        UiLang::Zh => ZH[ix.min(6)],
        UiLang::En => EN[ix.min(6)],
    }
}

pub fn duration_h(h: u64) -> String {
    duration_h_in(ui_lang(), h)
}

pub fn duration_h_in(lang: UiLang, h: u64) -> String {
    match lang {
        UiLang::Zh => format!("{h} 小时"),
        UiLang::En => format!("{h}h"),
    }
}

pub fn duration_hm_in(lang: UiLang, h: u64, m: u64) -> String {
    match lang {
        UiLang::Zh => format!("{h} 小时 {m} 分"),
        UiLang::En => format!("{h}h {m}m"),
    }
}

pub fn duration_m(m: u64) -> String {
    duration_m_in(ui_lang(), m)
}

pub fn duration_m_in(lang: UiLang, m: u64) -> String {
    match lang {
        UiLang::Zh => format!("{m} 分"),
        UiLang::En => format!("{m}m"),
    }
}

pub fn duration_s(s: u64) -> String {
    duration_s_in(ui_lang(), s)
}

pub fn duration_s_in(lang: UiLang, s: u64) -> String {
    match lang {
        UiLang::Zh => format!("{s} 秒"),
        UiLang::En => format!("{s}s"),
    }
}

pub fn process_ms(ms: u64) -> String {
    process_ms_in(ui_lang(), ms)
}

pub fn process_ms_in(lang: UiLang, ms: u64) -> String {
    if ms >= 60_000 || lang == UiLang::En {
        return oneasr_core::format_process_ms(ms);
    }
    if ms < 1000 {
        format!("{ms} 毫秒")
    } else if ms < 10_000 {
        format!("{:.1} 秒", ms as f64 / 1000.0)
    } else {
        format!("{} 秒", (ms + 500) / 1000)
    }
}

pub fn elapsed(label: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("用时 {label}"),
        UiLang::En => format!("took {label}"),
    }
}

/// 拖动反馈气泡里的边界提示文案（None 表示不附加提示）。
pub(crate) fn cue_drag_boundary_text(
    hint: crate::app::subtitle_timeline::CueDragBoundaryHint,
    lang: UiLang,
) -> Option<String> {
    use crate::app::subtitle_timeline::CueDragBoundaryHint as H;
    match (hint, lang) {
        (H::PrevAdjacent, UiLang::Zh) => Some("已紧邻上一条字幕".to_owned()),
        (H::PrevAdjacent, UiLang::En) => Some("Flush against previous subtitle".to_owned()),
        (H::NextAdjacent, UiLang::Zh) => Some("已紧邻下一条字幕".to_owned()),
        (H::NextAdjacent, UiLang::En) => Some("Flush against next subtitle".to_owned()),
        (H::GapPrev(ms), UiLang::Zh) => Some(format!("距上一条还剩 {ms} ms")),
        (H::GapPrev(ms), UiLang::En) => Some(format!("{ms} ms to previous subtitle")),
        (H::GapNext(ms), UiLang::Zh) => Some(format!("距下一条还剩 {ms} ms")),
        (H::GapNext(ms), UiLang::En) => Some(format!("{ms} ms to next subtitle")),
        (H::MediaStart, UiLang::Zh) => Some("已到媒体起点".to_owned()),
        (H::MediaStart, UiLang::En) => Some("At media start".to_owned()),
        (H::MediaEnd, UiLang::Zh) => Some("已到媒体末尾".to_owned()),
        (H::MediaEnd, UiLang::En) => Some("At media end".to_owned()),
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn unsaved_labels_separate_dialog_objects_from_standalone_status_sentences() {
        assert_eq!(
            dirty_script_object_in(UiLang::Zh, "sample.srt"),
            "sample.srt（文稿）"
        );
        assert_eq!(
            dirty_script_object_in(UiLang::En, "sample.srt"),
            "sample.srt (script)"
        );
        assert_eq!(
            se_dirty_object_in(UiLang::Zh, "sample.srt"),
            "sample.srt（字幕）"
        );
        assert_eq!(
            se_dirty_object_in(UiLang::En, "sample.srt"),
            "sample.srt (subtitle)"
        );

        assert_eq!(
            dirty_script_status_in(UiLang::Zh, "sample.srt"),
            "文稿：sample.srt 未保存"
        );
        assert_eq!(
            dirty_script_status_in(UiLang::En, "sample.srt"),
            "Script: sample.srt unsaved"
        );
        assert_eq!(
            se_dirty_status_in(UiLang::Zh, "sample.srt"),
            "字幕：sample.srt 未保存"
        );
        assert_eq!(
            se_dirty_status_in(UiLang::En, "sample.srt"),
            "Subtitle: sample.srt unsaved"
        );

        for text in [
            dirty_script_object_in(UiLang::Zh, "sample.srt"),
            se_dirty_object_in(UiLang::Zh, "sample.srt"),
            dirty_script_status_in(UiLang::Zh, "sample.srt"),
            se_dirty_status_in(UiLang::Zh, "sample.srt"),
            dirty_script_object_in(UiLang::En, "sample.srt"),
            se_dirty_object_in(UiLang::En, "sample.srt"),
        ] {
            assert!(!text.contains("的字幕"), "不能出现「的字幕」粘连：{text}");
            assert!(!text.contains("的文稿"), "不能出现「的文稿」粘连：{text}");
        }

        let parts_zh = vec![
            L::NAV_SETTINGS.get(UiLang::Zh).to_owned(),
            se_dirty_object_in(UiLang::Zh, "sample.srt"),
        ];
        let body_zh = quit_body_in(UiLang::Zh, &parts_zh, false);
        assert!(
            body_zh.contains("未保存：设置、sample.srt（字幕）"),
            "关闭确认正文：{body_zh}"
        );
        assert!(
            !body_zh.contains("的字幕"),
            "关闭确认不能出现「的字幕」：{body_zh}"
        );
        let body_en = quit_body_in(
            UiLang::En,
            &[
                L::NAV_SETTINGS.get(UiLang::En).to_owned(),
                se_dirty_object_in(UiLang::En, "sample.srt"),
            ],
            false,
        );
        assert_eq!(body_en, "Unsaved: Settings, sample.srt (subtitle)\n");
    }

    #[test]
    fn history_filter_summary_formats_visible_and_selected_in_explicit_language() {
        assert_eq!(
            history_filter_summary_in(UiLang::Zh, 3, 2),
            "3 条 · 已选 2 条"
        );
        assert_eq!(
            history_filter_summary_in(UiLang::En, 3, 2),
            "3 items · 2 selected"
        );
        assert_eq!(history_filter_summary_in(UiLang::Zh, 0, 0), "0 条");
        assert_eq!(history_filter_summary_in(UiLang::En, 3, 0), "3 items");
    }
    use super::*;
    use oneasr_core::ModelId;
    use oneasr_core::update::UpdateError;

    #[test]
    fn model_download_size_uses_decimal_units() {
        assert_eq!(format_size(915_000_000), "915 MB");
        assert_eq!(format_size(4_300_000_000), "4.3 GB");
    }

    #[test]
    fn hotword_empty_hint_stays_short_and_bilingual() {
        for lang in [UiLang::Zh, UiLang::En] {
            assert!(!L::HW_EMPTY_HINT.get(lang).contains('\n'));
            assert!(!L::HW_EMPTY_HINT.get(lang).trim().is_empty());
        }
    }

    #[test]
    fn queue_readiness_missing_names_models_without_duplicating_builtin() {
        // 内置时间轴与转写共用 Cohere Nano：两个引擎都没好也只点一次名，并写明原因。
        let zh = queue_readiness_missing_in(
            UiLang::Zh,
            "Cohere Nano",
            false,
            Some("model folder not found"),
            "Cohere Nano",
            false,
            false,
            Some("model folder not found"),
        )
        .expect("missing summary");
        assert_eq!(
            zh.matches("Cohere Nano").count(),
            1,
            "内置同源不该写两遍：{zh}"
        );
        assert!(
            zh.contains("缺少") && zh.contains(L::ENGINE_NO_MODEL.zh),
            "{zh}"
        );

        // 转写好了但外接对齐器没下：只点对齐器的名。
        let en = queue_readiness_missing_in(
            UiLang::En,
            "Qwen 0.6B",
            true,
            None,
            "Ultra",
            false,
            false,
            Some("alignment model incomplete"),
        )
        .expect("missing aligner");
        assert!(!en.contains("Qwen 0.6B") && en.contains("Ultra"), "{en}");
        assert!(en.contains(L::ENGINE_MODEL_PARTIAL.en), "{en}");

        // 纯 TXT 不参与对齐：对齐器未就绪不算缺失。
        assert!(
            queue_readiness_missing_in(
                UiLang::Zh,
                "Qwen 0.6B",
                true,
                None,
                "Ultra",
                false,
                true,
                None,
            )
            .is_none()
        );
    }

    #[test]
    fn batch4_model_copy_names_download_size_and_explicit_entries() {
        assert!(L::MODELS_GROUP_ASR_HINT.zh.contains("标题"));
        assert!(L::MODELS_GROUP_ASR_HINT.en.contains("title"));
        assert!(L::MODELS_GROUP_ALIGN_HINT.zh.contains("各转写模型卡片"));
        assert!(
            L::MODELS_GROUP_ALIGN_HINT
                .en
                .contains("each transcription model card")
        );
        assert!(
            L::MODELS_GROUP_HOTWORD_HINT
                .zh
                .contains("与转写模型共用模型文件")
        );
        assert!(
            L::MODELS_GROUP_HOTWORD_HINT
                .en
                .contains("shares model files")
        );
        assert_eq!(L::MODELS_DOWNLOAD_SIZE.zh, "下载体积");
        assert_eq!(L::MODELS_DOWNLOAD_SIZE.en, "Download size");
        assert_eq!(L::MODELS_INFO_SIZE.en, "Download size");
        assert_eq!(
            L::MODELS_HINT_INT8.zh,
            "8 位量化：下载体积更小、通常显存占用更低"
        );
        assert_eq!(
            L::MODELS_HINT_INT8.en,
            "8-bit quantized: smaller download, usually lower VRAM"
        );
        assert_eq!(L::TIMING_NONE.zh, "无需时间轴");
        assert_eq!(L::TIMING_NONE.en, "No timeline needed");
        assert!(!L::MODELS_HINT_ULTRA.zh.contains("对齐"));
        assert!(!L::MODELS_HINT_CTC.zh.contains("对齐"));
        // 术语底线：界面上「对齐」不当作「时间轴」的界面叫法混写。
        for s in [
            L::MODELS_GROUP_ALIGN,
            L::MODELS_GROUP_ALIGN_HINT,
            L::TIMING_NONE,
            L::MODELS_BADGE_NATIVE_TIMING,
        ] {
            assert!(!s.zh.contains("对齐"), "{}", s.zh);
        }
    }

    #[test]
    fn setup_variant_hint_is_just_the_tradeoff() {
        assert_eq!(
            setup_variant_hint(UiLang::Zh),
            "下载体积更小、通常显存占用更低"
        );
        assert_eq!(
            setup_variant_hint(UiLang::En),
            "Smaller download, usually lower VRAM"
        );
        for lang in [UiLang::Zh, UiLang::En] {
            for text in [setup_variant_hint(lang), L::MODELS_HINT_INT8.get(lang)] {
                assert!(
                    !text.contains("精度不变") && !text.contains("same accuracy"),
                    "{text}"
                );
            }
        }
    }

    #[test]
    fn preset_delete_title_names_the_preset() {
        assert_eq!(
            se_preset_delete_title_in(UiLang::Zh, "夜场"),
            "删除「夜场」？"
        );
        assert_eq!(
            se_preset_delete_title_in(UiLang::En, "Night"),
            "Delete \"Night\"?"
        );
    }

    #[test]
    fn polish_hint_is_one_short_english_line() {
        assert_eq!(L::S_HINT_POLISH.zh, "只改标点与空格，不动文字");
        assert_eq!(L::S_HINT_POLISH.en, "Changes punctuation and spacing only");
        assert!(!L::S_HINT_POLISH.en.contains('\n'));
    }

    #[test]
    fn dialog_commands_use_ellipsis_and_immediate_commands_do_not() {
        let opens_dialog = [
            L::QUEUE_ADD,
            L::QUEUE_ADD_MEDIA,
            L::MATCH_ADD_TASK,
            L::TR_PICK,
            L::HISTORY_BATCH_EXPORT,
            L::HISTORY_EXPORT,
            L::S_BROWSE,
            L::SE_EXPORT_SRT,
            L::SE_EXPORT_VTT,
            L::SE_EXPORT_ASS,
            L::SE_EXPORT_LRC,
            L::S_SHORTCUTS_MANAGE,
        ];
        let immediate = [
            L::ENGINE_OPEN_MODELS,
            L::SE_EXPORT,
            L::GUIDE_GO_QUEUE,
            L::HW_ADD_WORD,
            L::S_LOG_OPEN,
            L::GUIDE_GO_MODELS,
        ];
        for label in opens_dialog {
            assert!(
                label.zh.ends_with('…') && label.en.ends_with('…'),
                "打开对话框的命令两种语言都要有省略号：{:?}",
                (label.zh, label.en)
            );
            assert!(!label.zh.contains("...") && !label.en.contains("..."));
        }
        for label in immediate {
            assert!(
                !label.zh.contains('…') && !label.en.contains('…'),
                "立刻完成的命令不能带省略号：{:?}",
                (label.zh, label.en)
            );
        }
    }

    #[test]
    fn variant_display_tag_says_quantized_not_int8() {
        for id in [
            ModelId::Qwen3Asr06BInt8,
            ModelId::Qwen3Asr17BInt8,
            ModelId::CohereTranscribe2BInt8,
            ModelId::CohereTranscribeNanoInt8,
        ] {
            assert_eq!(variant_display_tag(id, UiLang::Zh), "量化", "{id:?}");
            assert_eq!(variant_display_tag(id, UiLang::En), "Quantized", "{id:?}");
        }
    }

    #[test]
    fn native_timestamps_hint_is_just_no_external_aligner() {
        // 开关行只说结论：「开启后直接输出词级时间轴」这类前半句是废话。
        assert_eq!(
            L::MODELS_NATIVE_TS_HINT.get(UiLang::Zh),
            "无需外挂时间轴模型"
        );
        assert_eq!(
            L::MODELS_NATIVE_TS_HINT.get(UiLang::En),
            "No external aligner needed"
        );
    }

    #[test]
    fn update_failures_are_short_sentences() {
        let zh = update_failed(&UpdateError::Network, UiLang::Zh);
        let en = update_failed(&UpdateError::RateLimited, UiLang::En);
        assert!(zh.contains("网络不可用"), "{zh}");
        assert!(en.contains("too many requests"), "{en}");
        let http = update_failed(&UpdateError::Http(503), UiLang::Zh);
        assert!(http.contains("503"), "{http}");

        assert!(!zh.contains("network unavailable"), "{zh}");
        assert!(!http.contains("GitHub responded"), "{http}");
    }

    #[test]
    fn transcript_size_names_the_measured_unit_with_plurals() {
        assert_eq!(
            transcript_size(3, 24, false, UiLang::En),
            "3 lines · 24 words"
        );
        assert_eq!(transcript_size(3, 24, false, UiLang::Zh), "3 行 · 24 词");
        assert_eq!(transcript_size(3, 57, true, UiLang::Zh), "3 行 · 57 字");
        assert_eq!(transcript_size(1, 1, false, UiLang::En), "1 line · 1 word");
        assert_eq!(transcript_size(1, 1, true, UiLang::En), "1 line · 1 char");
        assert_eq!(transcript_size(2, 1, false, UiLang::En), "2 lines · 1 word");
        assert_eq!(transcript_size(1, 9, true, UiLang::En), "1 line · 9 chars");
    }

    #[test]
    fn se_volume_tooltip_bilingual() {
        assert_eq!(
            se_volume_tooltip_in(UiLang::Zh, true, 75, "M"),
            "取消静音 (M) · 滚轮调音量（75%）"
        );
        assert_eq!(
            se_volume_tooltip_in(UiLang::Zh, false, 50, "Shift+M"),
            "静音 (Shift+M) · 滚轮调音量（50%）"
        );
        assert_eq!(
            se_volume_tooltip_in(UiLang::En, true, 75, "M"),
            "Unmute (M) · Scroll for volume (75%)"
        );
        assert_eq!(
            se_volume_tooltip_in(UiLang::En, false, 50, "Ctrl+M"),
            "Mute (Ctrl+M) · Scroll for volume (50%)"
        );
    }

    #[test]
    fn se_cue_summary_names_the_measured_unit_with_plurals() {
        assert_eq!(
            se_cue_summary_in(UiLang::En, 3, 24, false),
            "3 cues · 24 words"
        );
        assert_eq!(se_cue_summary_in(UiLang::Zh, 3, 24, false), "3 条 · 24 词");
        assert_eq!(se_cue_summary_in(UiLang::Zh, 3, 57, true), "3 条 · 57 字");
        assert_eq!(se_cue_summary_in(UiLang::En, 1, 1, false), "1 cue · 1 word");
        assert_eq!(se_cue_summary_in(UiLang::En, 1, 1, true), "1 cue · 1 char");
        assert_eq!(
            se_cue_summary_in(UiLang::En, 2, 1, false),
            "2 cues · 1 word"
        );
        assert_eq!(se_cue_summary_in(UiLang::En, 1, 9, true), "1 cue · 9 chars");
    }

    #[test]
    fn script_lines_use_singular_for_one_line() {
        assert_eq!(script_lines_in(UiLang::En, 1), "1 line");
        assert_eq!(script_lines_in(UiLang::En, 3), "3 lines");
        assert_eq!(script_lines_in(UiLang::Zh, 1), "1 行");
        assert_eq!(script_lines_in(UiLang::Zh, 3), "3 行");
    }

    #[test]
    fn transcript_diagnostics_use_the_measured_unit() {
        assert_eq!(
            transcript_cursor_status(3, 19, 16, false, UiLang::Zh),
            "第 3 行 · 19 / 16 词 · 超出建议"
        );
        assert_eq!(
            transcript_budget_pill(18, true, UiLang::En),
            "Recommended ≤ 18 chars per line"
        );
        assert_eq!(transcript_over_budget_jump(1, UiLang::En), "1 long line");
        assert_eq!(transcript_output_format("SRT", UiLang::Zh), "输出 SRT");
        assert_eq!(transcript_output_format("SRT", UiLang::En), "Output: SRT");
    }

    #[test]
    fn source_blocker_and_polish_body_copy_are_bilingual_and_scoped() {
        for avail in [
            crate::app::task::SourceAvailability::Missing,
            crate::app::task::SourceAvailability::Inaccessible,
        ] {
            for lang in [UiLang::Zh, UiLang::En] {
                let reason = source_unavailable_in(
                    lang,
                    avail.label(lang).unwrap(),
                    "model folder clip.wav",
                );
                assert!(!is_model_reason(&reason), "{reason}");
                assert_eq!(short_reason_in(lang, &reason), reason, "{reason}");
                assert!(reason.contains("model folder clip.wav"), "{reason}");
            }
        }
        assert_eq!(L::SOURCE_MISSING.get(UiLang::Zh), "源文件缺失");
        assert_eq!(L::SOURCE_MISSING.get(UiLang::En), "Source file missing");
        assert_eq!(L::SOURCE_INACCESSIBLE.get(UiLang::Zh), "无法访问源文件");
        assert_eq!(
            L::SOURCE_INACCESSIBLE.get(UiLang::En),
            "Source file inaccessible"
        );

        let zh = L::POLISH_BODY.get(UiLang::Zh);
        assert!(zh.contains("保存文稿"), "{zh}");
        assert!(zh.contains("开始匹配或启动任务时也会先保存"), "{zh}");
        assert!(zh.contains("只读格式") && zh.contains("无源路径"), "{zh}");
        assert!(!zh.contains("后才写入源文件"), "{zh}");
        let en = L::POLISH_BODY.get(UiLang::En);
        assert!(en.contains("Save script"), "{en}");
        assert!(en.contains("starting a match or task also saves"), "{en}");
        assert!(
            en.contains("Read-only") && en.contains("without a source path"),
            "{en}"
        );
        assert!(!en.contains("changes only after you save"), "{en}");
    }

    #[test]
    fn model_reason_is_scoped() {
        assert!(is_model_reason("语音识别模型文件不完整: 缺少 x"));
        assert!(is_model_reason("时间轴 权重不在位"));
        assert!(is_model_reason(
            "Speech recognition model folder not found: /tmp/models"
        ));
        assert!(is_model_reason(
            "Speech recognition model files are incomplete (config.json (missing)): /tmp/models"
        ));
        assert!(is_model_reason(
            "no .nemo weights found in /tmp/models (Fluid Speech Pro is a single fluid-speech-pro.nemo)"
        ));
        assert!(!is_model_reason("热词组「组 2」还没有词"));
        assert!(!is_model_reason(
            "\"zh\" is not supported by Fluid Speech Pro — pick another language or switch models in settings"
        ));
    }

    #[test]
    fn engine_reason_maps_keywords() {
        assert_eq!(
            engine_reason("语音识别 模型目录不存在: D:/models"),
            t(L::ENGINE_NO_MODEL)
        );
        assert_eq!(
            engine_reason("时间轴 权重不完整: 缺少 model.safetensors"),
            t(L::ENGINE_MODEL_PARTIAL)
        );
        assert_eq!(
            engine_reason_in(
                UiLang::En,
                "Speech recognition model folder not found: /tmp/models"
            ),
            L::ENGINE_NO_MODEL.get(UiLang::En)
        );
        assert_eq!(
            engine_reason_in(
                UiLang::En,
                "Speech recognition model files are incomplete (config.json (missing)): /tmp/models"
            ),
            L::ENGINE_MODEL_PARTIAL.get(UiLang::En)
        );
        assert_eq!(engine_reason("端口被占用"), t(L::ENGINE_NOT_READY));
    }

    #[test]
    fn duration_helpers_pair_up() {
        for (lang, want) in [(UiLang::Zh, "29 秒"), (UiLang::En, "29s")] {
            assert_eq!(duration_s_in(lang, 29), want, "{lang:?}");
        }
        for (lang, want) in [(UiLang::Zh, "5 分"), (UiLang::En, "5m")] {
            assert_eq!(duration_m_in(lang, 5), want, "{lang:?}");
        }
        for (lang, want) in [(UiLang::Zh, "2 小时"), (UiLang::En, "2h")] {
            assert_eq!(duration_h_in(lang, 2), want, "{lang:?}");
        }
        for (lang, want) in [(UiLang::Zh, "1 小时 5 分"), (UiLang::En, "1h 5m")] {
            assert_eq!(duration_hm_in(lang, 1, 5), want, "{lang:?}");
        }
    }

    #[test]
    fn alignment_cell_labels_are_bilingual_and_distinct() {
        use oneasr_core::subtitle::styled::AssAlignment;
        let mut zh = std::collections::BTreeSet::new();
        let mut en = std::collections::BTreeSet::new();
        for alignment in AssAlignment::ALL {
            let label = se_align_str(alignment);
            assert!(
                !label.zh.is_empty() && !label.en.is_empty(),
                "{alignment:?}"
            );
            assert_ne!(label.zh, label.en, "{alignment:?}");
            assert!(zh.insert(label.zh), "中文重了：{}", label.zh);
            assert!(en.insert(label.en), "英文重了：{}", label.en);
        }
        assert_eq!(zh.len(), 9);
        assert_eq!(en.len(), 9);
    }

    #[test]
    fn models_card_action_names_the_object_and_the_state() {
        assert_eq!(
            models_card_action(UiLang::Zh, "Qwen3-ASR 0.6B", false),
            "设为默认：Qwen3-ASR 0.6B"
        );
        assert_eq!(
            models_card_action(UiLang::Zh, "Qwen3-ASR 0.6B", true),
            "Qwen3-ASR 0.6B（当前默认）"
        );
        assert_eq!(
            models_card_action(UiLang::En, "Qwen3-ASR 0.6B", false),
            "Set as default: Qwen3-ASR 0.6B"
        );
    }

    #[test]
    fn process_time_keeps_the_language_of_the_ui() {
        for (lang, ms, want) in [
            (UiLang::Zh, 420, "420 毫秒"),
            (UiLang::Zh, 1_500, "1.5 秒"),
            (UiLang::Zh, 12_400, "12 秒"),
            (UiLang::Zh, 68_000, "1:08"),
            (UiLang::En, 1_500, "1.5 s"),
            (UiLang::En, 12_400, "12 s"),
        ] {
            assert_eq!(process_ms_in(lang, ms), want, "{lang:?} / {ms} ms");
        }
    }

    #[test]
    fn model_short_label_localizes_quantized() {
        // 量化版简写名在中文界面写作「量化」，不能漏出英文 Quantized；
        // 基础版与专有名词简写名两语言一致。
        assert_eq!(
            short_label_in(ModelId::CohereTranscribe2BInt8, UiLang::Zh),
            "Cohere 2B 量化"
        );
        assert_eq!(
            short_label_in(ModelId::CohereTranscribe2BInt8, UiLang::En),
            "Cohere 2B Quantized"
        );
        assert_eq!(
            short_label_in(ModelId::CohereTranscribeNanoInt8, UiLang::Zh),
            "Cohere Nano 量化"
        );
        assert_eq!(
            short_label_in(ModelId::CohereTranscribeNanoInt8, UiLang::En),
            "Cohere Nano Quantized"
        );
        assert_eq!(
            short_label_in(ModelId::Qwen3Asr17BInt8, UiLang::Zh),
            "Qwen 1.7B 量化"
        );
        assert_eq!(
            short_label_in(ModelId::CohereTranscribe2B, UiLang::Zh),
            "Cohere 2B"
        );
        for lang in [UiLang::Zh, UiLang::En] {
            assert_eq!(short_label_in(ModelId::QwenAlignUltra, lang), "Ultra");
            assert_eq!(short_label_in(ModelId::OmniAsrCtc300M, lang), "CTC");
        }
        assert_eq!(
            ModelId::QwenAlignUltra.label(UiLang::Zh),
            "ForcedAligner Ultra"
        );
        assert_eq!(
            ModelId::OmniAsrCtc300M.label(UiLang::En),
            "omniASR-CTC 300M"
        );
    }

    #[test]
    fn remaining_time_formatter_boundaries_are_bilingual() {
        use std::time::Duration;
        let cases = [
            (0, None, None),
            (1, Some("剩余约 1 秒"), Some("~1s left")),
            (59, Some("剩余约 59 秒"), Some("~59s left")),
            (60, Some("剩余约 60 秒"), Some("~60s left")),
            (89, Some("剩余约 89 秒"), Some("~89s left")),
            (90, Some("剩余约 2 分钟"), Some("~2 min left")),
            (150, Some("剩余约 3 分钟"), Some("~3 min left")),
        ];
        for (secs, zh, en) in cases {
            assert_eq!(
                remaining_in(UiLang::Zh, Duration::from_secs(secs)).as_deref(),
                zh,
                "中文 {secs}s"
            );
            assert_eq!(
                remaining_in(UiLang::En, Duration::from_secs(secs)).as_deref(),
                en,
                "英文 {secs}s"
            );
        }
    }

    #[test]
    fn source_language_labels_follow_the_ui_language() {
        assert_eq!(source_language_label("zh", UiLang::Zh), "中文普通话");
        assert_eq!(
            source_language_label("zh", UiLang::En),
            "Chinese (Mandarin)"
        );
        assert_eq!(source_language_label("yue", UiLang::En), "Cantonese");
        assert_eq!(source_language_short("zh", UiLang::Zh), "中文");
        assert_eq!(source_language_short("zh", UiLang::En), "ZH");
        assert_eq!(source_language_short("yue", UiLang::En), "YUE");
    }

    #[test]
    fn queue_blocked_names_non_model_reasons_instead_of_blaming_models() {
        let lang_zh = oneasr_core::i18n::language_not_supported_by_model("zh", "Fluid Speech Pro");
        assert!(!is_model_reason(&lang_zh), "{lang_zh}");
        let msg = queue_blocked_in(UiLang::Zh, &lang_zh);
        assert_eq!(msg, lang_zh, "非模型原因必须原样展示真正原因");
        assert!(!msg.contains("模型还没就绪"));

        let hotword_zh = oneasr_core::i18n::hotword_group_empty("空组");
        assert!(!is_model_reason(&hotword_zh));
        assert_eq!(queue_blocked_in(UiLang::Zh, &hotword_zh), hotword_zh);
        let model_zh = "语音识别 模型目录不存在: /tmp/models";
        assert!(is_model_reason(model_zh));
        assert!(queue_blocked_in(UiLang::Zh, model_zh).contains("模型还没就绪"));

        let lang_en = "\"zh\" is not supported by Fluid Speech Pro — pick another language or switch models in settings";
        assert!(!is_model_reason(lang_en), "{lang_en}");
        let msg = queue_blocked_in(UiLang::En, lang_en);
        assert_eq!(msg, lang_en, "non-model blocker must keep its own wording");
        assert!(!msg.contains("Models are not ready"));
        let hotword_en = oneasr_core::i18n::hotword_group_empty("Empty");
        assert_eq!(queue_blocked_in(UiLang::En, &hotword_en), hotword_en);
        let model_en = "Speech recognition model folder not found: /tmp/models";
        assert!(queue_blocked_in(UiLang::En, model_en).contains("Models are not ready"));
    }

    #[test]
    fn batch6_script_and_timeline_copy_are_unambiguous_and_keep_writeback_rules() {
        use crate::app::subtitle_timeline::CueDragBoundaryHint as H;
        // P1-6：文稿整理不再与设置页「字幕美化」同名，写回规则原样保留。
        assert_eq!(L::S_POLISH.get(UiLang::Zh), "字幕美化");
        for item in [L::TR_POLISH, L::POLISH_TITLE, L::POLISH_OK] {
            assert_eq!(item.get(UiLang::Zh), "整理文稿…");
            assert_eq!(item.get(UiLang::En), "Polish script…");
        }
        for lang in [UiLang::Zh, UiLang::En] {
            let body = L::POLISH_BODY.get(lang);
            assert!(body.contains("ASCII"), "{body}");
            assert!(body.contains("SRT"), "{body}");
        }
        assert_eq!(L::TR_REPLACE_ONE.get(UiLang::Zh), "替换当前");
        assert_eq!(L::TR_REPLACE_ALL.get(UiLang::Zh), "全部替换");
        assert_eq!(L::TR_REPLACE_ONE.get(UiLang::En), "Replace current");
        assert_eq!(L::TR_REPLACE_ALL.get(UiLang::En), "Replace all");
        assert_eq!(L::TASK_START_ALIGN.get(UiLang::Zh), "开始匹配");
        assert_eq!(L::TASK_START_ALIGN.get(UiLang::En), "Start matching");

        // X06 / X14 文案。
        for tip in [L::MATCH_CTC_OPEN, L::MATCH_CTC_MISSING] {
            for lang in [UiLang::Zh, UiLang::En] {
                let s = tip.get(lang);
                assert!(s.contains("CTC"), "{s}");
                assert!(
                    s.contains("文稿匹配固定使用 CTC") || s.contains("always uses the CTC"),
                    "{s}"
                );
            }
        }
        assert!(L::SE_BURN_DIRTY_TIP.zh.contains("不会保存字幕文件"));
        assert_eq!(
            L::SE_EXPORT_ASS.get(UiLang::Zh),
            L::SE_EXPORT_STYLED.get(UiLang::Zh)
        );
        assert_eq!(
            L::SE_EXPORT_ASS.get(UiLang::En),
            L::SE_EXPORT_STYLED.get(UiLang::En)
        );
        assert!(L::SE_EXPORT_ASS.zh.ends_with('…') && L::SE_EXPORT_ASS.en.ends_with('…'));
        assert!(L::SE_EXPORT_ASS_TIP.zh.contains("不保存当前文档"));
        assert!(L::SE_EXPORT_ASS_TIP.en.contains("does not save"));

        assert_eq!(
            cue_drag_boundary_text(H::PrevAdjacent, UiLang::Zh).as_deref(),
            Some("已紧邻上一条字幕")
        );
        assert_eq!(
            cue_drag_boundary_text(H::NextAdjacent, UiLang::En).as_deref(),
            Some("Flush against next subtitle")
        );
        assert_eq!(
            cue_drag_boundary_text(H::GapNext(3), UiLang::Zh).as_deref(),
            Some("距下一条还剩 3 ms")
        );
    }

    #[test]
    fn script_copy_uses_current_ui_labels() {
        assert!(L::MATCH_ADD_TASK_TIP.zh.contains("一起拖入"));
        assert!(L::MATCH_ADD_TASK_TIP.en.contains("together"));
        assert!(L::SCRIPT_NO_MEDIA.zh.contains("「挂载文稿」"));
        assert!(L::SCRIPT_NO_MEDIA.en.contains("Attach script"));
        assert!(!L::SCRIPT_NO_MEDIA.zh.contains("加文稿"));
    }

    #[test]
    fn shortcut_hints_swap_modifier_per_platform_in_both_languages() {
        use super::{ShortcutPlatform, shortcut_for};
        for lang in [UiLang::Zh, UiLang::En] {
            for (entry, mac, other) in [
                (L::SAVE_SHORTCUT, "Cmd+S", "Ctrl+S"),
                (L::TR_UNDO_TIP, "Cmd+Z", "Ctrl+Z"),
                (L::TR_REDO_TIP, "Cmd+Shift+Z", "Ctrl+Shift+Z"),
                (L::TR_FIND_TIP, "Cmd+F", "Ctrl+F"),
                (L::TR_EDITOR_HINTS, "Cmd+F", "Ctrl+F"),
                (L::TR_REPLACE_TOGGLE_TIP, "Cmd+Shift+F", "Ctrl+H"),
            ] {
                let text = entry.get(lang);
                let mac_text = shortcut_for(ShortcutPlatform::Mac, text);
                let other_text = shortcut_for(ShortcutPlatform::Other, text);
                assert!(
                    mac_text.contains(mac),
                    "{lang:?} {text:?} 在 macOS 应包含 {mac}，实际 {mac_text:?}"
                );
                assert!(
                    !mac_text.contains("Ctrl+"),
                    "{lang:?} {text:?} 在 macOS 不应出现 Ctrl+：{mac_text:?}"
                );
                assert!(
                    other_text.contains(other),
                    "{lang:?} {text:?} 在非 macOS 应包含 {other}，实际 {other_text:?}"
                );
                assert!(
                    !other_text.contains("Cmd+"),
                    "{lang:?} {text:?} 在非 macOS 不应出现 Cmd+：{other_text:?}"
                );
            }
            let editor = shortcut_for(ShortcutPlatform::Mac, L::TR_EDITOR_HINTS.get(lang));
            assert!(editor.contains("Cmd+S"), "编辑器提示也要整句替换：{editor}");
        }
        assert_eq!(ShortcutPlatform::Mac.modifier(), "Cmd+");
        assert_eq!(ShortcutPlatform::Other.modifier(), "Ctrl+");
    }
}

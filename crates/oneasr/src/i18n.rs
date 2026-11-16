//! GUI 界面文案双语表（zh / en）。
//!
//! 机制（[`UiLang`](oneasr_core::i18n::UiLang) / [`Str`] / `t` / 系统语言探测）
//! 在 `oneasr_core::i18n`；本文件只集中**界面标签**。管线自产的消息
//! （错误、阶段名、下载进度、统计时长）的双语表在 core 的 `i18n`。
//!
//! 规则：
//! - 新增文案 zh / en 必须成对书写（编译期保证同构）；
//! - 带参数的句子写成接受参数的小函数，返回拼好的 `String`，两种语言的
//!   语序差异在函数内消化；占位符两侧必须一致（`scripts/verify-i18n.py` 会查）；
//! - 纯格式化函数显式接收 `UiLang` 参数，不读全局（单测不依赖运行环境）。

use oneasr_core::i18n::{Str, UiLang, ui_lang};

/// 取词函数（转发 core 机制，方便 `crate::i18n::t(...)` 全路径调用）。
pub use oneasr_core::i18n::t;

/// 界面标签表。调用方式：`t(L::NAV_QUEUE)`。
#[allow(non_snake_case)]
pub mod L {
    use super::Str;

    // ---- 侧栏导航 ----
    pub const NAV_QUEUE: Str = Str::new("队列", "Queue");
    pub const NAV_TRANSCRIPT: Str = Str::new("文稿", "Transcript");
    pub const NAV_HOTWORDS: Str = Str::new("热词", "Hotwords");
    pub const NAV_STATS: Str = Str::new("统计", "Stats");
    pub const NAV_HISTORY: Str = Str::new("历史", "History");
    pub const NAV_SETTINGS: Str = Str::new("设置", "Settings");
    pub const NAV_GUIDE: Str = Str::new("指南", "Guide");

    // ---- 托盘菜单 ----
    pub const TRAY_SHOW: Str = Str::new("显示窗口", "Show window");
    pub const TRAY_QUIT: Str = Str::new("退出", "Quit");

    // ---- 状态栏：引擎 chip / 未保存 ----
    pub const ENGINE_ASR: Str = Str::new("转写", "ASR");
    pub const ENGINE_ALIGN: Str = Str::new("对齐", "Align");
    pub const ENGINE_SKIPPED: Str = Str::new("不参与", "not used");
    pub const ENGINE_READY: Str = Str::new("就绪", "ready");
    pub const ENGINE_NO_MODEL: Str = Str::new("模型缺失", "model missing");
    pub const ENGINE_MODEL_PARTIAL: Str = Str::new("模型不完整", "model incomplete");
    pub const ENGINE_NOT_READY: Str = Str::new("未就绪", "not ready");
    /// 状态栏提示的复制入口（路径、错误原因）。
    pub const TIP_HINT_COPY: Str = Str::new("点击复制", "Click to copy");
    pub const HINT_COPIED: Str = Str::new("已复制", "Copied");
    pub const SETTINGS_LOAD_FAILED: Str = Str::new(
        "设置读取失败，已用默认值启动；详情见日志",
        "Could not read settings; started with defaults (see the log)",
    );
    pub const HOTWORDS_LOAD_FAILED: Str = Str::new(
        "热词库读取失败，已用可用部分启动；详情见日志",
        "Could not read the hotword library; started with what was readable (see the log)",
    );

    // ---- 队列 ----
    pub const QUEUE_EMPTY: Str = Str::new("还没有任务", "No tasks yet");
    pub const QUEUE_EMPTY_HINT: Str = Str::new(
        "添加音视频或 TXT / SRT 文稿，也可以直接拖进窗口",
        "Add media with an optional TXT / SRT script, or drop files into the window",
    );
    pub const QUEUE_START_ALL: Str = Str::new("全部开始", "Start all");
    pub const QUEUE_CLEAR: Str = Str::new("清空", "Clear");
    pub const QUEUE_CLEAR_CONFIRM: Str = Str::new("确认清空", "Confirm clear");
    pub const QUEUE_STOP_ALL: Str = Str::new("全部停止", "Stop all");
    pub const QUEUE_ADD: Str = Str::new("添加", "Add");
    pub const TASK_PENDING: Str = Str::new("待处理", "Pending");
    pub const TASK_QUEUED: Str = Str::new("排队中", "Queued");
    pub const TASK_RUNNING: Str = Str::new("进行中", "Running");
    pub const TASK_DONE: Str = Str::new("完成", "Done");
    pub const TASK_FAILED: Str = Str::new("失败", "Failed");
    pub const TASK_CANCELLED: Str = Str::new("已取消", "Cancelled");
    pub const TASK_PREPARING: Str = Str::new("准备中", "Preparing");
    pub const TASK_START: Str = Str::new("开始转写", "Start");
    pub const TASK_START_THIS: Str = Str::new("开始转写这一行", "Start this file");
    pub const TASK_STOP: Str = Str::new("停止转写", "Stop");
    pub const TASK_OPEN_DIR: Str = Str::new("打开所在文件夹", "Show in folder");
    pub const TASK_REMOVE: Str = Str::new("删除这一行", "Remove this row");
    pub const TASK_MORE: Str = Str::new("这一行的更多操作", "More actions for this row");
    pub const TASK_APPLY_ALL: Str =
        Str::new("把这行参数应用到全部", "Apply this row's settings to all");
    pub const TASK_COPY_ERROR: Str = Str::new("复制错误原因", "Copy error");
    pub const TASK_NO_ERROR: Str = Str::new("这一行没有错误原因", "No error on this row");
    pub const ERROR_COPIED: Str = Str::new("错误原因已复制", "Error copied");
    pub const TASK_OPEN_OUTPUT: Str = Str::new("打开输出文件", "Open output file");
    pub const TASK_OPEN_OUTPUT_DIR: Str = Str::new("打开输出所在文件夹", "Show output in folder");
    pub const CLEAR_RUNNING_CONFIRM: Str = Str::new(
        "有任务在运行：再点一次「清空」会先停止再清空",
        "A task is running: click Clear again to stop it, then clear",
    );
    pub const TASK_NO_OUTPUT: Str = Str::new("这一行还没有输出文件", "No output file yet");
    pub const TASK_TIMING: Str = Str::new("耗时明细", "Time breakdown");
    pub const TASK_RETRY_HINT: Str =
        Str::new("点右侧的开始按钮重试", "Use Start on the right to retry");
    pub const QUEUE_LANG: Str = Str::new("识别语言", "Source language");
    pub const UNDO: Str = Str::new("撤销", "Undo");
    pub const UNDONE: Str = Str::new("已撤销", "Undone");
    pub const ROW_REMOVED: Str =
        Str::new("已删除这一行，可以撤销", "Row removed, undo is available");
    pub const SCRIPT_REMOVED_UNDO: Str =
        Str::new("已移除文稿，可以撤销", "Script removed, undo is available");
    pub const HW_CHIP_TOOLTIP: Str = Str::new("这一行用哪个热词组", "Hotword group for this row");
    pub const HW_CHIP_NONE: Str = Str::new("无热词", "No hotwords");
    pub const SCRIPT_ATTACH: Str = Str::new("加文稿", "Add script");

    // ---- 文稿屏 ----
    pub const TR_BACK: Str = Str::new("队列", "Queue");
    pub const TR_BACK_TIP: Str = Str::new("返回队列（选中行不变）", "Back to the queue");
    pub const TR_PREV: Str = Str::new("上一条任务", "Previous task");
    pub const TR_NEXT: Str = Str::new("下一条任务", "Next task");
    pub const TR_SPLIT: Str = Str::new("智能断句", "Split long lines");
    pub const TR_SPLIT_TIP: Str = Str::new(
        "智能断句：只拆过长的行，一个字都不动",
        "Split: only breaks over-long lines, the wording stays untouched",
    );
    pub const TR_POLISH: Str = Str::new("美化", "Beautify");
    pub const TR_POLISH_TIP: Str = Str::new(
        "美化：标点、全半角、中英文之间加空格（不改行）",
        "Beautify: punctuation, full/half width, spacing between CJK and Latin (lines stay as they are)",
    );
    pub const TR_RELOAD: Str = Str::new("重新读取", "Reload");
    pub const TR_RELOAD_TIP: Str = Str::new(
        "重新读取：丢掉暂存改动，回到文件里的内容",
        "Reload: drops the staged edits and goes back to the file",
    );
    pub const TR_REMOVE: Str = Str::new("移除文稿", "Remove script");
    pub const TR_REMOVE_TIP: Str = Str::new(
        "移除文稿：只解除绑定，不改动文件",
        "Remove: unbinds the script, the file itself is untouched",
    );
    pub const TR_PICK: Str = Str::new("选择文稿", "Choose a script");
    pub const TR_COL_INDEX: Str = Str::new("序号", "No.");
    pub const TR_COL_TEXT: Str = Str::new("正文", "Text");
    pub const TR_COL_CHARS: Str = Str::new("字数", "Chars");
    pub const TR_NONE_ROW: Str = Str::new("这一行还没有挂文稿", "This row has no script yet");
    pub const TR_NO_TASK_EMPTY: Str = Str::new("还没有可编辑的文稿", "Nothing to edit yet");
    pub const TR_NO_TASK_EMPTY_HINT: Str = Str::new(
        "这里编辑的文本会用于打轴；也可以把 txt / srt 拖进来",
        "Text edited here is used for alignment; you can also drop a txt / srt",
    );
    pub const TR_NO_TASK_TITLE: Str = Str::new("未选择任务", "No task selected");
    pub const TR_NO_TASK_HINT: Str = Str::new(
        "在队列里选一行就能编辑它的文稿",
        "Pick a queue row to edit its script",
    );
    pub const TR_PAIR_HINT: Str = Str::new(
        "点「选择文稿」挑一份，或把它和音视频一起拖进窗口",
        "Use Choose a script, or drop it together with the audio/video",
    );
    pub const SCRIPT_LABEL: Str = Str::new("文稿", "Script");
    pub const TR_SAVE: Str = Str::new("保存文稿", "Save script");
    pub const TR_UNSAVED: Str = Str::new("未保存", "Unsaved");
    pub const TR_REREAD_TITLE: Str = Str::new("放弃未保存的修改？", "Discard unsaved changes?");
    pub const TR_REREAD_DESC: Str = Str::new(
        "重新读取会丢掉这次编辑，回到文件里的内容。",
        "Re-reading will discard your edits and reload the file.",
    );
    pub const TR_REREAD_OK: Str = Str::new("放弃并重读", "Discard and re-read");
    pub const TR_SAVE_TIP: Str = Str::new(
        "写回源文件；SRT 保留原时间码，只换字幕正文",
        "Write back to the source file; SRT keeps its timings and only swaps the cue text",
    );
    pub const TR_SAVED: Str = Str::new("文稿已保存", "Script saved");
    pub const TR_SAVE_NO_PATH: Str = Str::new(
        "这份文稿没有源文件，没法保存回去",
        "This script has no source file to save back to",
    );
    pub const TR_EDIT_TIP: Str = Str::new(
        "点一下改这一行（Enter 提交）",
        "Click to edit this line (Enter commits)",
    );
    pub const TR_EDIT_LOCKED: Str = Str::new(
        "排队 / 运行中的文稿不能改",
        "A queued or running script is locked",
    );
    pub const TR_BAD_SRT: Str = Str::new(
        "这份 SRT 里找不到时间码，没法安全回写",
        "No timecodes found in this SRT; refusing to write it back",
    );

    // ---- 历史屏 ----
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
    pub const HISTORY_MODE_TRANSCRIBE: Str = Str::new("识别转写", "Transcribe");
    pub const HISTORY_MODE_ALIGN: Str = Str::new("文稿对齐", "Align script");
    pub const HISTORY_SELECT_ALL: Str = Str::new("全选", "Select all");
    pub const HISTORY_EXPORT: Str = Str::new("导出", "Export");
    pub const HISTORY_DELETE: Str = Str::new("删除", "Delete");
    pub const HISTORY_DELETE_DESC: Str = Str::new(
        "会同时删除磁盘上的历史文件，无法撤销。",
        "The history files on disk are deleted too. This cannot be undone.",
    );
    pub const HISTORY_EXPORT_TITLE: Str = Str::new("导出历史", "Export history");
    pub const HISTORY_EXPORT_FORMATS: Str = Str::new("选择格式", "Formats");
    pub const HISTORY_EXPORT_PICK: Str = Str::new("选择导出目录", "Choose export folder");
    pub const HISTORY_EXPORT_CANCEL: Str = Str::new("取消", "Cancel");
    pub const HISTORY_NO_FORMATS: Str = Str::new(
        "选中的记录没有可导出的格式",
        "The selected records have no exportable format",
    );
    pub const HISTORY_COL_TIME: Str = Str::new("时间", "Time");
    pub const HISTORY_COL_FILE: Str = Str::new("文件", "File");
    pub const HISTORY_COL_LANG: Str = Str::new("语言", "Language");
    pub const HISTORY_COL_DURATION: Str = Str::new("时长", "Duration");

    // ---- 热词屏 ----
    pub const HW_NEW_GROUP: Str = Str::new("新建词组", "New group");
    pub const HW_SAVE: Str = Str::new("保存热词", "Save hotwords");
    pub const HW_ADD_WORD: Str = Str::new("添加", "Add");
    pub const HW_LANG_NOTE: Str = Str::new(
        "热词只对中文音频生效。",
        "Hotwords apply to Chinese audio only.",
    );
    pub const HW_ADD_WORD_TIP: Str = Str::new(
        "中英文逗号或换行分隔，可一次粘贴一整列词",
        "Separate with commas or newlines; paste a whole list at once",
    );
    pub const HW_ADD_WORD_PLACEHOLDER: Str = Str::new(
        "输入或粘贴词表，Enter 批量添加",
        "Type or paste words, Enter to add",
    );
    pub const HW_WORD_ADDED: Str = Str::new("已加词（记得保存）", "Word added (save to apply)");
    pub const HW_WORD_DUPLICATE: Str =
        Str::new("这个词已经在组里了", "That word is already in this group");
    pub const HW_EMPTY: Str = Str::new(
        "还没有词组，点右上角的 + 新建一个",
        "No groups yet — use + in the top right",
    );
    pub const HW_GROUP_EMPTY: Str = Str::new("这一组还没有词", "This group has no words yet");
    pub const HW_SET_DEFAULT: Str = Str::new("设为默认组", "Set as default");
    pub const HW_DEFAULT_BADGE: Str = Str::new("默认组", "Default group");
    pub const HW_DEFAULT_ENABLED: Str = Str::new("新任务默认用热词", "Bind new tasks by default");
    pub const HW_DEFAULT_HINT: Str = Str::new(
        "只影响新加入的任务；每行仍可单独改",
        "Only new tasks; each row can still override",
    );
    pub const HW_MODEL_MISSING: Str = Str::new(
        "热词模型未就绪：SenseVoiceSmall",
        "Hotword model missing: SenseVoiceSmall",
    );
    pub const HW_MODEL_HINT: Str = Str::new(
        "下载后才能用热词，约 940 MB",
        "Download it to use hotwords, about 940 MB",
    );
    pub const HW_MODEL_DOWNLOAD: Str = Str::new("下载 940 MB", "Download 940 MB");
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

    // ---- 统计屏 ----
    pub const STATS_EMPTY: Str = Str::new("还没有记录", "Nothing recorded yet");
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
    pub const STATS_TREND_FULL: Str = Str::new("满格 ≥1 小时", "Full bar ≥ 1 h");

    // ---- 指南屏 ----
    pub const GUIDE_TITLE: Str = Str::new("开始使用", "Get started");
    pub const GUIDE_HINT: Str = Str::new(
        "设好模型与格式，音视频就能变成字幕；带文稿还能自动打轴",
        "Set up models and formats, then audio becomes subtitles; add a script to auto-align",
    );
    pub const GUIDE_STEP_MODEL: Str = Str::new("模型", "Models");
    pub const GUIDE_STEP_OUTPUT: Str = Str::new("输出格式", "Output format");
    pub const GUIDE_STEP_FILE: Str = Str::new("转一个文件", "Transcribe a file");
    pub const GUIDE_GO_SETTINGS: Str = Str::new("去设置", "Open Settings");
    pub const GUIDE_GO_QUEUE: Str = Str::new("去队列", "Go to queue");
    pub const GUIDE_GO_OUTPUT: Str = Str::new("设置输出", "Set output");
    pub const GUIDE_SKIP: Str = Str::new("跳过引导", "Skip the guide");
    pub const GUIDE_DOWNLOAD: Str = Str::new("下载模型", "Download model");
    pub const WELCOME_DONE: Str = Str::new(
        "引导已完成，下次不再自动打开",
        "Guide finished; it will not open automatically again",
    );
    pub const GUIDE_ADD_FILE: Str = Str::new("添加文件", "Add files");
    pub const GUIDE_ALL_READY: Str = Str::new(
        "全部就绪，可以开始转写或打轴了",
        "All set — transcribe or align",
    );
    pub const GUIDE_STEPS_LEFT: Str = Str::new("还差几步就能开始", "A few steps to go");
    pub const GUIDE_PICK_MODEL: Str = Str::new("选择模型目录", "Choose model folder");
    pub const GUIDE_DRAG_HINT: Str = Str::new(
        "把音视频拖进窗口，或在队列里点「添加」",
        "Drop audio or video into the window, or use Add in the queue",
    );
    pub const GUIDE_NO_FORMAT: Str =
        Str::new("至少选一种输出格式", "Pick at least one output format");

    // ---- 设置屏：骨架与分页 ----
    pub const S_UNSAVED: Str = Str::new("未保存", "Unsaved");
    pub const S_SAVE: Str = Str::new("保存", "Save");
    pub const S_NO_CHANGES: Str = Str::new("没有未保存的更改", "No unsaved changes");
    pub const S_DISCARD: Str = Str::new("放弃", "Discard");
    pub const S_TAB_GENERAL: Str = Str::new("通用", "General");
    pub const S_TAB_OUTPUT: Str = Str::new("输出", "Output");
    pub const S_TAB_MODELS: Str = Str::new("模型", "Models");
    pub const S_TAB_INFERENCE: Str = Str::new("推理", "Inference");
    pub const S_TAB_SYSTEM: Str = Str::new("系统", "System");

    // ---- 设置屏：通用 ----
    pub const S_GENERAL_DESC: Str = Str::new(
        "界面语言、默认识别语言、提示音、关窗行为",
        "Interface language, default source language, sounds, closing behaviour",
    );
    pub const S_UI_LANG: Str = Str::new("界面语言", "Interface language");
    pub const S_UI_LANG_DESC: Str = Str::new(
        "切换后立即生效；其它设置仍要保存。",
        "Takes effect right away; other settings still need Save.",
    );
    pub const S_UI_LANG_SYSTEM: Str = Str::new("跟随系统", "System");
    pub const S_UI_LANG_ZH: Str = Str::new("中文", "中文");
    pub const S_DEFAULT_LANG: Str = Str::new("默认识别语言", "Default source language");
    pub const S_DEFAULT_LANG_DESC: Str = Str::new(
        "新加入的任务默认用它，行上还能单独改",
        "New tasks start with it; each row can still override it",
    );
    pub const S_SOUND: Str = Str::new("提示音", "Sounds");
    pub const S_SOUND_DESC: Str = Str::new("点击音与完成提示音", "Click and completion cues");
    pub const S_TRAY: Str = Str::new("关闭时隐藏到托盘", "Hide to tray on close");
    pub const S_TRAY_DESC: Str = Str::new(
        "关闭窗口时收进托盘，任务继续跑，从托盘菜单唤回（Windows 隐藏窗口，其它平台最小化）",
        "Closing sends the app to the tray and keeps tasks running; the tray menu brings it back (hidden on Windows, minimized elsewhere)",
    );

    // ---- 设置屏：输出 ----
    pub const S_OUTPUT_DESC: Str = Str::new(
        "字幕格式、保存位置、排版规则",
        "Formats, destination and layout rules",
    );
    pub const S_ALONGSIDE: Str = Str::new("保存到源文件旁边", "Save next to the source file");
    pub const S_ALONGSIDE_DESC: Str = Str::new(
        "关掉则写入下面这个输出目录",
        "Turn it off to write into the output folder below",
    );
    pub const S_OUTPUT_DIR: Str = Str::new("输出目录", "Output folder");
    pub const S_FORMATS: Str = Str::new("输出格式", "Formats");
    pub const S_KEEP_ONE: Str = Str::new("至少保留一个", "Keep at least one");
    pub const S_ONE_FORMAT: Str =
        Str::new("至少保留一种输出格式", "Keep at least one output format");
    pub const S_POLISH: Str = Str::new("字幕美化", "Beautify subtitles");
    pub const S_POLISH_DESC: Str = Str::new(
        "标点、全半角、中英文之间加空格（不重新断行）",
        "Punctuation, full/half width, CJK–Latin spacing (no re-wrapping)",
    );
    pub const S_HAN: Str = Str::new("中文字形", "Chinese script");
    pub const S_HAN_DESC: Str = Str::new("仅中文/粤语源生效", "Chinese and Cantonese sources only");
    pub const S_HAN_SIMPLIFIED: Str = Str::new("简体", "Simplified");
    pub const S_HAN_TRADITIONAL: Str = Str::new("繁体", "Traditional");
    pub const S_SEGMENT: Str = Str::new("字幕长度", "Segment length");
    pub const S_SEGMENT_DESC: Str =
        Str::new("断句时的目标行长", "Target line length when splitting");
    pub const S_SEG_SHORT: Str = Str::new("短", "Short");
    pub const S_SEG_NORMAL: Str = Str::new("标准", "Normal");
    pub const S_SEG_LOOSE: Str = Str::new("宽松", "Loose");
    pub const S_BROWSE: Str = Str::new("选择", "Browse");

    // ---- 添加文件 ----
    pub const ADD_FILE_TITLE: Str = Str::new("添加音视频或文稿", "Add media or script");
    pub const ADD_FILE_FILTER: Str = Str::new("音视频 / TXT / SRT", "Media / TXT / SRT");

    // ---- 设置屏：模型 ----
    pub const S_MODELS_DESC: Str = Str::new(
        "转写、对齐、热词粗转各自的权重目录",
        "Weight folders for recognition, alignment and hotword recall",
    );
    pub const S_ASR_MODEL: Str = Str::new("转写模型", "Recognition model");
    pub const S_ASR_MODEL_DESC: Str = Str::new(
        "尺寸与量化决定速度、精度与显存；每个变体各记一个目录",
        "Size and quantization set speed, accuracy and VRAM; each variant keeps its own folder",
    );
    pub const S_ASR_DIR: Str = Str::new("转写模型目录", "Recognition folder");
    pub const S_ALIGN_MODEL: Str = Str::new("对齐模型", "Aligner model");
    pub const S_ALIGN_DESC: Str = Str::new(
        "只出 TXT 时不需要对齐",
        "Not needed when only TXT is written",
    );
    pub const S_ALIGN_DIR: Str = Str::new("对齐模型目录", "Aligner folder");
    pub const S_SENSEVOICE_DIR: Str = Str::new("热词模型目录", "Hotword model folder");
    pub const S_STATUS: Str = Str::new("当前状态", "Status");
    pub const S_ASR_STATE: Str = Str::new("转写状态", "Recognition status");
    pub const S_ALIGN_STATE: Str = Str::new("对齐状态", "Alignment status");
    pub const S_SENSEVOICE_STATE: Str = Str::new("热词状态", "Hotword status");
    pub const S_MODEL_READY: Str = Str::new("已就绪", "Ready");
    pub const S_MODEL_MISSING: Str = Str::new("权重不在位", "Weights missing");
    pub const S_MODEL_NOT_NEEDED: Str =
        Str::new("当前输出格式不需要它", "Not needed by the current formats");
    pub const S_MODEL_DOWNLOAD: Str = Str::new("下载模型", "Download model");
    pub const S_MODEL_DOWNLOAD_TIP: Str = Str::new(
        "下载到这个模型自己的目录",
        "Downloads into this model's own folder",
    );
    pub const S_MODEL_CANCEL: Str = Str::new("取消下载", "Cancel download");
    pub const S_OPEN_FOLDER: Str = Str::new("打开文件夹", "Open folder");
    pub const S_MODELS_RESET: Str = Str::new("重置模型配置", "Reset model folders");
    pub const S_RESET_ACTION: Str = Str::new("重置", "Reset");
    pub const S_MODELS_RESET_DESC: Str = Str::new(
        "三个角色都回到安装布局，已选的模型不变",
        "All three roles go back to the install layout; the chosen models stay",
    );
    pub const S_MODELS_RESET_DONE: Str = Str::new(
        "模型目录已回到安装布局，保存后生效",
        "Model folders are back to the install layout; save to apply",
    );

    // ---- 设置屏：推理 ----
    pub const S_INFERENCE_DESC: Str = Str::new("后端与分块参数", "Backend and chunking");
    pub const S_BACKEND: Str = Str::new("推理后端", "Backend");
    pub const S_BACKEND_DESC: Str = Str::new(
        "自动 = 有显卡用显卡，否则回落到 CPU",
        "Auto = use the GPU when there is one, otherwise fall back to CPU",
    );
    pub const S_AUTO: Str = Str::new("自动", "Auto");
    /// 识别语言 id 查不到时的回退名。
    pub const S_LANG_FALLBACK: Str = Str::new("中文普通话", "Chinese Mandarin");
    pub const S_MAX_TOKENS: Str = Str::new("单块最大 token", "Max tokens per chunk");
    pub const S_STEP_DOWN: Str = Str::new("减少", "Decrease");
    pub const S_STEP_UP: Str = Str::new("增加", "Increase");
    pub const S_MAX_TOKENS_DESC: Str = Str::new(
        "每个音频块的最大输出 token；太小会截断长句。",
        "Maximum output tokens per audio chunk; too small truncates long sentences.",
    );
    pub const S_CHUNK_SEC: Str = Str::new("分块目标时长（秒）", "Chunk target (seconds)");
    pub const S_CHUNK_SEC_DESC: Str = Str::new(
        "VAD 之后每块的目标长度",
        "Target length per chunk after VAD",
    );

    // ---- 设置屏：系统 ----
    pub const S_SYSTEM_DESC: Str = Str::new(
        "配置文件位置与恢复默认",
        "Config file location and factory defaults",
    );
    pub const S_CONFIG_FILE: Str = Str::new("配置文件", "Config file");
    pub const S_CONFIG_FILE_DESC: Str = Str::new("保存后写入这里", "Written here on save");
    pub const S_COPY_PATH: Str = Str::new("复制路径", "Copy path");
    pub const S_RESET: Str = Str::new("恢复默认", "Restore defaults");
    pub const S_RESET_LABEL: Str = Str::new("重置所有设置", "Reset all settings");
    pub const S_RESET_DESC: Str = Str::new(
        "只改界面里的值，保存后才落盘",
        "Only changes the values on screen; written on save",
    );
    pub const S_TASK_LOG: Str = Str::new("任务日志", "Task log");
    pub const S_TASK_LOG_DESC: Str = Str::new(
        "任务失败与崩溃都记在同一份日志里",
        "Task failures and crashes share one file",
    );
    pub const S_LOG_OPEN: Str = Str::new("打开", "Open");
    pub const S_LOG_REVEAL: Str = Str::new("定位", "Show in folder");
    pub const S_LOG_CLEAR: Str = Str::new("清空", "Clear");
    pub const LOG_CLEAR_TITLE: Str = Str::new("清空任务日志?", "Clear the task log?");
    pub const LOG_CLEAR_DESC: Str = Str::new(
        "失败与崩溃的本地记录会被删除，无法撤销。",
        "Local failure and crash records will be deleted. This cannot be undone.",
    );

    // ---- 设置 · 系统 · 检查更新（只检查，不下载：用户 2026-11-13 定的口径）----
    pub const S_UPDATE: Str = Str::new("版本与更新", "Version and updates");
    pub const S_UPDATE_DESC: Str = Str::new(
        "只检查有没有新版本；下载与安装仍在 GitHub 的发布页手动完成",
        "Only checks whether a newer release exists; download and install stay manual on GitHub",
    );
    pub const UPDATE_CHECK: Str = Str::new("检查更新", "Check for updates");
    pub const UPDATE_CHECKING: Str = Str::new("检查中…", "Checking…");
    pub const UPDATE_RECHECK: Str = Str::new("重新检查", "Check again");
    pub const UPDATE_RETRY: Str = Str::new("重试", "Retry");
    pub const UPDATE_AVAILABLE: Str = Str::new("发现新版本", "Update available");

    pub const UPDATE_LATEST: Str = Str::new("已是最新", "Up to date");
    pub const UPDATE_CURRENT: Str = Str::new("当前版本", "Current version");
    pub const UPDATE_FAILED: Str = Str::new("无法检查更新", "Could not check for updates");
    pub const LOG_CLEARED: Str = Str::new("日志已清空", "Log cleared");

    // ---- 应用层消息（状态栏 / 提示） ----
    pub const PATH_COPIED: Str = Str::new("路径已复制", "Path copied");
    pub const NO_PENDING: Str = Str::new("没有待处理的任务", "No pending tasks");
    pub const SCRIPT_ATTACHED_OK: Str = Str::new("已挂上文稿", "Script attached");
    pub const SCRIPT_NO_MEDIA: Str = Str::new(
        "没有可配对的媒体：把它和同名音视频一起拖进来，或在某一行上点「加文稿」",
        "No matching media: drop it together with the same-named audio/video, or use Add script on a row",
    );
    pub const SPLITTING: Str = Str::new("正在断句…", "Splitting…");
    pub const SPLIT_DONE: Str = Str::new("已按长度断句", "Long lines split");
    pub const POLISHED: Str = Str::new("已美化", "Beautified");
    pub const CLI_MISSING: Str = Str::new(
        "找不到 oneasr-cli（先 cargo build -p oneasr-cli）",
        "oneasr-cli not found (run cargo build -p oneasr-cli first)",
    );
    pub const WORKER_EXITED: Str =
        Str::new("转写进程意外退出", "The transcriber exited unexpectedly");
    pub const DOWNLOAD_CANCELLED: Str = Str::new("下载已取消", "Download cancelled");
    pub const SETTINGS_SAVED_OK: Str = Str::new("设置已保存", "Settings saved");
    pub const SETTINGS_DISCARDED: Str = Str::new("已放弃未保存的改动", "Unsaved changes discarded");
    pub const DEFAULTS_RESTORED: Str = Str::new(
        "已恢复默认值（保存后生效）",
        "Defaults restored (applies on save)",
    );
    pub const PATH_UPDATED: Str =
        Str::new("已更新路径（记得保存）", "Folder updated (save to apply)");
    pub const GROUP_NAME: Str = Str::new("组名", "Group name");
    pub const NOT_NEEDED_TXT: Str = Str::new("纯文本输出时不需要", "Not needed for TXT-only runs");

    // ---- 未保存改动 / 退出守卫 ----
    pub const DIRTY_SETTINGS: Str = Str::new("设置有未保存的改动", "Settings have unsaved changes");
    pub const DIRTY_HOTWORDS: Str = Str::new("热词有未保存的改动", "Hotwords have unsaved changes");
    pub const DIRTY_SCRIPT: Str = Str::new("文稿有未保存的改动", "Script has unsaved changes");
    pub const DIRTY_SCRIPT_OF: Str = Str::new("的文稿", "'s script");
    pub const DIRTY_GO_SAVE: Str = Str::new("去处理未保存的改动", "Review unsaved");
    pub const SAVE_SHORTCUT: Str = Str::new("保存（Ctrl+S）", "Save (Ctrl+S)");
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
    pub const POLISH_TITLE: Str =
        Str::new("把文稿收成字幕体？", "Polish the script for subtitles?");
    pub const POLISH_BODY: Str = Str::new(
        "会把逗号、句号收成空格，并统一全半角；点「保存文稿」后才写入源文件。",
        "This turns commas and periods into spaces and normalizes width; the source file changes only after you save.",
    );
    pub const POLISH_OK: Str = Str::new("美化", "Polish");
    pub const RESET_SETTINGS_TITLE: Str =
        Str::new("恢复全部默认设置？", "Restore all default settings?");
    pub const RESET_SETTINGS_BODY: Str = Str::new(
        "所有设置会回到默认值；界面语言保持不变，保存后才落盘。",
        "All settings return to their defaults; the UI language is kept and nothing is written until you save.",
    );
    pub const RESET_SETTINGS_OK: Str = Str::new("恢复默认", "Restore defaults");
    pub const HW_DELETE_TITLE: Str = Str::new("删除这个词组？", "Delete this group?");
    pub const HW_DELETE_OK: Str = Str::new("删除词组", "Delete group");
    pub const HISTORY_COL_MODE: Str = Str::new("类型", "Type");
    pub const HISTORY_LOCAL_ONLY: Str = Str::new(
        "仅列本机保留的记录；累计见统计",
        "Only records kept on this device; totals are in Stats",
    );
    pub const SPLIT_NO_CHANGE: Str =
        Str::new("当前正文无需断句", "This script needs no re-splitting");
    pub const TASK_START_ALIGN: Str = Str::new("开始打轴", "Start aligning");
    pub const TASK_STOP_ALIGN: Str = Str::new("停止打轴", "Stop aligning");
    // ---- 指南 · 模型库（样张） ----
    pub const GUIDE_MORE: Str = Str::new("深入了解", "Go deeper");
    pub const MODEL_LIBRARY: Str = Str::new("模型库", "Model library");
    pub const GUIDE_MODELS_ENTRY_DESC: Str = Str::new(
        "每个模型的角色、取舍与能力边界",
        "What each model does, where it fits, and its limits",
    );
    pub const MODEL_STAGE_TITLE: Str = Str::new("五张模型卡", "Five model cards");
    pub const MODEL_STAGE_HINT: Str =
        Str::new("点击卡片翻到背面。", "Click a card to see the other side.");
    pub const MODEL_STAGE_COUNT: Str = Str::new("5 张", "5 cards");
    pub const MODEL_TYPE_ASR: Str = Str::new("语音识别", "Speech recognition");
    pub const MODEL_TYPE_ALIGN: Str = Str::new("对齐", "Alignment");
    pub const MODEL_PARAM: Str = Str::new("参数", "Parameters");
    pub const MODEL_PRECISION: Str = Str::new("精度", "Precision");
    pub const MODEL_QUANT: Str = Str::new("量化", "Quantization");
    pub const MODEL_QUANT_INT8: Str = Str::new("可量化 int8", "int8 available");
    pub const MODEL_LANG: Str = Str::new("语言", "Languages");
    pub const MODEL_LANG_MULTI: Str = Str::new("多语", "Multilingual");
    pub const MODEL_LANG_FIVE: Str = Str::new("5 语", "5 languages");
    pub const MODEL_LANG_DASH: Str = Str::new("—", "—");
    pub const MODEL_READ: Str = Str::new("查看规格 →", "See specs →");
    pub const MODEL_FLIP_BACK: Str = Str::new("翻回正面", "Flip back");
    pub const MODEL_FIT: Str = Str::new("适合", "Good at");
    pub const MODEL_AVOID: Str = Str::new("不适合", "Not ideal for");
    pub const MODEL_SPECS: Str = Str::new("规格", "Specs");
    pub const MODEL_TYPE: Str = Str::new("模型类型", "Model type");
    pub const MODEL_ARCH: Str = Str::new("架构", "Architecture");
    pub const MODEL_DEVELOPER: Str = Str::new("开发者", "Developer");
    pub const MODEL_LICENSE: Str = Str::new("许可", "License");
    pub const MODEL_SOURCE: Str = Str::new("来源", "Source");
    pub const MODEL_LICENSE_SEE: Str = Str::new("见官方模型卡", "See official model card");
    pub const MODEL_LICENSE_APACHE: Str = Str::new("Apache-2.0", "Apache-2.0");
    pub const MODEL_SOURCE_QWEN: Str = Str::new("Qwen 官方模型卡", "Qwen official model card");
    pub const MODEL_SOURCE_CTC: Str = Str::new("Meta Omnilingual ASR", "Meta Omnilingual ASR");
    pub const MODEL_SOURCE_SENSEVOICE: Str =
        Str::new("SenseVoice 官方模型卡", "SenseVoice official model card");
    pub const MODEL_06B_SUMMARY: Str = Str::new(
        "轻量、低显存；适合短音频与日常转写。",
        "Light and low-VRAM; good for short audio and everyday transcription.",
    );
    pub const MODEL_06B_FIT_1: Str = Str::new("短音频、清晰人声", "Short audio, clear speech");
    pub const MODEL_06B_FIT_2: Str = Str::new("低显存机器", "Low-VRAM machines");
    pub const MODEL_06B_FIT_3: Str = Str::new("日常快速转写", "Everyday quick transcription");
    pub const MODEL_06B_AVOID_1: Str = Str::new("强噪声、长会议", "Heavy noise, long meetings");
    pub const MODEL_06B_AVOID_2: Str =
        Str::new("需要最高精度的场景", "Cases that need maximum accuracy");
    pub const MODEL_17B_SUMMARY: Str = Str::new(
        "更大的 Qwen3-ASR；长音频、噪声与更高精度的选择。",
        "The larger Qwen3-ASR; for long audio, noise, and higher accuracy.",
    );
    pub const MODEL_17B_FIT_1: Str = Str::new("长音频、会议", "Long audio, meetings");
    pub const MODEL_17B_FIT_2: Str = Str::new("噪声环境", "Noisy recordings");
    pub const MODEL_17B_FIT_3: Str = Str::new("更高精度优先", "Accuracy first");
    pub const MODEL_17B_AVOID_1: Str = Str::new("低显存机器", "Low-VRAM machines");
    pub const MODEL_17B_AVOID_2: Str = Str::new("只做快速草稿", "Quick drafts only");
    pub const MODEL_CTC_SUMMARY: Str = Str::new(
        "整段文稿强制对齐；本应用的默认对齐引擎。",
        "Whole-script forced alignment; the default aligner in this app.",
    );
    pub const MODEL_CTC_FIT_1: Str = Str::new("整段文稿对齐", "Whole-script alignment");
    pub const MODEL_CTC_FIT_2: Str =
        Str::new("长句、连续语音", "Long sentences, continuous speech");
    pub const MODEL_CTC_FIT_3: Str = Str::new("默认配置", "The default setup");
    pub const MODEL_CTC_AVOID_1: Str = Str::new(
        "需要其它对齐策略",
        "When another alignment strategy is required",
    );
    pub const MODEL_QWEN_ALIGN_SUMMARY: Str = Str::new(
        "兼容旧档的强制对齐；新任务默认 CTC。",
        "Forced alignment kept for older projects; new tasks default to CTC.",
    );
    pub const MODEL_QWEN_ALIGN_FIT_1: Str = Str::new("兼容旧项目", "Older projects");
    pub const MODEL_QWEN_ALIGN_FIT_2: Str =
        Str::new("已有 Qwen 对齐档", "Existing Qwen alignment workflows");
    pub const MODEL_QWEN_ALIGN_AVOID_1: Str =
        Str::new("新任务（默认 CTC）", "New tasks (CTC is the default)");
    pub const MODEL_SENSEVOICE_SUMMARY: Str = Str::new(
        "轻量多语识别；热词的第一趟粗转。",
        "Light multilingual recognition; the first pass for hotwords.",
    );
    pub const MODEL_SENSEVOICE_FIT_1: Str = Str::new("热词粗转", "Hotword first pass");
    pub const MODEL_SENSEVOICE_FIT_2: Str = Str::new("多语短句", "Short multilingual clips");
    pub const MODEL_SENSEVOICE_FIT_3: Str = Str::new("低占用", "Low footprint");
    pub const MODEL_SENSEVOICE_AVOID_1: Str = Str::new("最终转写", "Final transcription");
    pub const MODEL_SENSEVOICE_AVOID_2: Str = Str::new("长音频", "Long audio");
    pub const GUIDE_STEP_SCRIPT: Str = Str::new("文稿对齐", "Align a script");
    pub const GUIDE_SCRIPT_HINT: Str = Str::new(
        "音视频 + 同名 TXT / SRT 一起拖入，自动打轴；也可以逐行改稿",
        "Drop audio/video with a same-name TXT / SRT to auto-align; edit lines if needed",
    );
    pub const GUIDE_STEP_FILE_MORE: Str = Str::new("继续转写或打轴", "Transcribe or align another");
    pub const GUIDE_GO_SCRIPT: Str = Str::new("去文稿", "Open script");
    // ---- 指南 · 说明书 ----
    pub const M_TITLE: Str = Str::new("说明书", "Manual");
    pub const M_DESC: Str = Str::new(
        "功能、参数与默认值，一页查清",
        "Features, settings and defaults in one place",
    );
    pub const M_TAB_FEATURES: Str = Str::new("功能", "Features");
    pub const M_TAB_SETTINGS: Str = Str::new("参数", "Settings");
    pub const M_TAB_MODELS: Str = Str::new("模型", "Models");
    pub const M_OPEN_SETTINGS: Str = Str::new("在设置中打开", "Open in Settings");
    pub const M_OPEN_MANUAL: Str = Str::new("打开说明书", "Open the manual");

    // ---- 说明书 · 功能 ----
    pub const M_F_QUEUE_BODY: Str = Str::new(
        "队列是处理任务的地方：每个音视频一行，可以带一份同名文稿；同一时刻只跑一个任务。",
        "The queue is where work happens: one row per media file, optionally with a same-name script; one task runs at a time.",
    );
    pub const M_F_QUEUE_1: Str = Str::new(
        "拖入音视频、文件夹、TXT 或 SRT；同名文稿自动配对。",
        "Drop media, folders, TXT or SRT; same-name scripts pair automatically.",
    );
    pub const M_F_QUEUE_2: Str = Str::new(
        "每行可选语言、热词组、挂文稿；运行中这些参数锁定。",
        "Each row can set its language, hotword group and script; those are locked while it runs.",
    );
    pub const M_F_QUEUE_3: Str = Str::new(
        "「全部开始」只跑待处理行；清空运行中的任务需要二次确认，删行和清空可撤销。",
        "Start all only picks pending rows; clearing running work asks twice, and row/queue removal can be undone.",
    );
    pub const M_F_QUEUE_4: Str = Str::new(
        "↑/↓ 选行，Enter 开始/停止，Delete 删行，Ctrl+O 添加。",
        "↑/↓ moves the selection, Enter starts/stops, Delete removes the row, Ctrl+O adds files.",
    );
    pub const M_F_TR_BODY: Str = Str::new(
        "文稿屏用于打磨字幕文本：逐行预览、编辑、断句、美化，保存回源文件。",
        "The transcript screen polishes subtitle text: preview, edit, split and tidy it, then save back to the source file.",
    );
    pub const M_F_TR_1: Str = Str::new(
        "从队列行的「文稿」进入；没有文稿时先选 TXT 或 SRT。",
        "Open it from a queue row’s Script button; pick a TXT or SRT first if none is attached.",
    );
    pub const M_F_TR_2: Str = Str::new(
        "点行进入编辑，Enter 提交，Esc 取消；智能断句只拆过长行，美化只改标点与空格。",
        "Click a line to edit, Enter commits, Esc cancels; smart split only breaks long lines, beautify only touches punctuation and spacing.",
    );
    pub const M_F_TR_3: Str = Str::new(
        "正文上的竖线是目标字幕长度，拖动按整字吸附，只在本次会话有效。",
        "The vertical guide marks the target subtitle length; dragging snaps to whole characters and only lasts this session.",
    );
    pub const M_F_TR_4: Str = Str::new(
        "SRT 保存要求行数与时间码对得上；对不上会拒绝写回。",
        "Saving an SRT requires the line count to match the timecodes; otherwise it refuses to write back.",
    );
    pub const M_F_HW_BODY: Str = Str::new(
        "热词用普通话拼音召回同音/近音词，提升中文专有名词的识别；其它语言不使用。",
        "Hotwords use Mandarin pinyin recall to catch similar-sounding names in Chinese; other languages do not use them.",
    );
    pub const M_F_HW_1: Str = Str::new(
        "顶部 Tab 是词组；每组可设为默认组，新任务默认绑定。",
        "Tabs are groups; one group can be the default and is bound to new tasks.",
    );
    pub const M_F_HW_2: Str = Str::new(
        "输入框支持逗号/换行批量粘贴；点 × 删除单个词。",
        "The input accepts comma/newline lists; click × to delete one word.",
    );
    pub const M_F_HW_3: Str = Str::new(
        "保存热词才写盘；未保存改动会阻止退出。",
        "Save hotwords writes them to disk; unsaved changes block quitting.",
    );
    pub const M_F_HW_4: Str = Str::new(
        "SenseVoiceSmall 负责粗转第一趟；模型未就绪时先下载。",
        "SenseVoiceSmall runs the first rough pass; download it first if it is not ready.",
    );
    pub const M_F_HIST_BODY: Str = Str::new(
        "历史只保留成功任务的本地副本，源文件或输出目录被移走也不影响再次导出。",
        "History keeps local copies of successful tasks, so moving the source or output folder does not break re-exporting.",
    );
    pub const M_F_HIST_1: Str = Str::new(
        "搜索文件名、源路径或日期；全选后可批量导出或删除。",
        "Search file name, source path or date; select all to export or delete in bulk.",
    );
    pub const M_F_HIST_2: Str = Str::new(
        "导出只列真实存在或能派生的格式；同名文件自动加 (2)。",
        "Export only offers formats that exist or can be derived; duplicate names get (2).",
    );
    pub const M_F_HIST_3: Str = Str::new(
        "删除会连磁盘副本一起删，不可撤销。",
        "Delete removes the local copies too, and cannot be undone.",
    );
    pub const M_F_STATS_BODY: Str = Str::new(
        "统计来自本地账本，记录成功与失败；时长、产出、语言与热力图只累计成功任务。",
        "Stats come from the local ledger and record successes and failures; duration, output, language and the heatmap only count successful tasks.",
    );
    pub const M_F_STATS_1: Str = Str::new(
        "年度热力图按绝对时长分档，不按当前最大值归一。",
        "The yearly heatmap uses absolute duration bands, not a moving maximum.",
    );
    pub const M_F_STATS_2: Str = Str::new(
        "按月、星期、语言分布；30 天趋势。",
        "Distribution by month, weekday and language; a 30-day trend.",
    );
    pub const M_F_STATS_3: Str = Str::new(
        "本次会话只列最近完成的任务；真实零显示 0，缺失显示 —。",
        "The session list shows only recent completions; real zeros print 0, missing values print —.",
    );

    // ---- 说明书 · 参数 ----
    pub const M_SET_OUTPUT_DIR: Str = Str::new(
        "不在源文件旁边时，成品写到这里。",
        "Where finished files are written when not saving next to the source.",
    );
    pub const M_SET_FORMATS: Str = Str::new(
        "SRT / TXT / ASS 可多选；SRT 与 ASS 需要对齐器，只出 TXT 时不需要。",
        "SRT / TXT / ASS can be combined; SRT and ASS need the aligner, TXT alone does not.",
    );
    pub const M_SET_ASR_DIR: Str = Str::new(
        "该模型变体的本地目录；选择后原样记住，不替你改写。",
        "Local folder for this model variant; a picked folder is remembered as-is.",
    );
    pub const M_SET_ASR_STATE: Str = Str::new(
        "权重是否完整；缺文件时给出下载入口。",
        "Whether the weights are complete; a download action appears when files are missing.",
    );
    pub const M_SET_ALIGN_DIR: Str = Str::new(
        "对齐模型的本地目录。",
        "Local folder for the aligner model.",
    );
    pub const M_SET_ALIGN_STATE: Str = Str::new(
        "权重是否完整；只出 TXT 时不需要。",
        "Whether the weights are complete; not needed when only TXT is written.",
    );
    pub const M_SET_HW_DIR: Str = Str::new(
        "SenseVoiceSmall 用于热词粗转；只有中文任务需要。",
        "SenseVoiceSmall runs the hotword first pass; only Chinese tasks need it.",
    );
    pub const M_SET_HW_STATE: Str = Str::new(
        "权重是否完整；缺文件时先下载。",
        "Whether the weights are complete; download first when files are missing.",
    );

    pub const M_META_UI_LANG: Str = Str::new(
        "默认：跟随系统 · 选项：跟随系统 / 中文 / English",
        "Default: System · Options: System / 中文 / English",
    );
    pub const M_META_DEFAULT_LANG: Str = Str::new(
        "默认：中文普通话 · 选项：11 种源语言",
        "Default: Chinese (Mandarin) · Options: 11 source languages",
    );
    pub const M_META_SOUND: Str = Str::new("默认：开", "Default: on");
    pub const M_META_TRAY: Str = Str::new("默认：关", "Default: off");
    pub const M_META_ALONGSIDE: Str = Str::new("默认：开", "Default: on");
    pub const M_META_OUTPUT_DIR: Str =
        Str::new("默认：<app_root>/output", "Default: <app_root>/output");
    pub const M_META_FORMATS: Str = Str::new(
        "默认：SRT · 至少保留一种",
        "Default: SRT · keep at least one",
    );
    pub const M_META_POLISH: Str = Str::new("默认：关", "Default: off");
    pub const M_META_HAN: Str = Str::new(
        "默认：保持识别器输出（通常为简体）· 仅中文/粤语",
        "Default: keep the recognizer output (usually Simplified) · Chinese/Cantonese only",
    );
    pub const M_META_SEGMENT: Str = Str::new(
        "默认：标准（中文 22 字）",
        "Default: Normal (22 CJK characters)",
    );
    pub const M_META_ASR_MODEL: Str = Str::new(
        "默认：0.6B fp16 · 可选 1.7B / int8",
        "Default: 0.6B fp16 · also 1.7B / int8",
    );
    pub const M_META_ASR_DIR: Str = Str::new(
        "默认：安装布局下的 models/…",
        "Default: models/… in the install layout",
    );
    pub const M_META_ASR_STATE: Str = Str::new(
        "下载到该模型自己的目录",
        "Downloads into this model’s own folder",
    );
    pub const M_META_ALIGN_MODEL: Str = Str::new(
        "默认：CTC 300M · Qwen 对齐器兼容旧档",
        "Default: CTC 300M · the Qwen aligner supports older projects",
    );
    pub const M_META_ALIGN_DIR: Str = Str::new(
        "默认：安装布局下的 models/…",
        "Default: models/… in the install layout",
    );
    pub const M_META_ALIGN_STATE: Str = Str::new(
        "只出 TXT 时可跳过",
        "Can be skipped when only TXT is written",
    );
    pub const M_META_HW_DIR: Str = Str::new(
        "默认：安装布局下的 models/SenseVoiceSmall",
        "Default: models/SenseVoiceSmall in the install layout",
    );
    pub const M_META_HW_STATE: Str = Str::new("热词功能使用", "Used by hotwords");
    pub const M_META_MODELS_RESET: Str = Str::new(
        "只改路径，不删文件",
        "Changes paths only; files are not deleted",
    );
    pub const M_META_BACKEND: Str = Str::new("默认：自动", "Default: Auto");
    pub const M_META_MAX_TOKENS: Str =
        Str::new("默认：2048 · 范围 64–8192", "Default: 2048 · range 64–8192");
    pub const M_META_CHUNK: Str = Str::new(
        "默认：60 秒 · 范围 30–180 秒",
        "Default: 60 s · range 30–180 s",
    );
    pub const M_META_UPDATE: Str = Str::new(
        "当前版本显示在控件旁",
        "The current version is shown next to the control",
    );
    pub const M_META_CONFIG: Str = Str::new("保存后写入", "Written on save");
    pub const M_META_LOG: Str = Str::new(
        "可打开、定位、清空；清空不可撤销",
        "Open, reveal or clear it; clearing cannot be undone",
    );
    pub const M_META_RESET: Str = Str::new("界面语言保持不变", "The interface language is kept");
}

/// `frankenstein.mp4 的文稿` / `script of frankenstein.mp4`。
pub fn dirty_script_of(name: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("{name}{}", t(L::DIRTY_SCRIPT_OF)),
        UiLang::En => format!("script of {name}"),
    }
}

/// 状态栏「去保存」前的整句：`设置有未保存的改动` / `Settings have unsaved changes`。
pub fn dirty_settings() -> String {
    t(L::DIRTY_SETTINGS).to_owned()
}
pub fn dirty_hotwords() -> String {
    t(L::DIRTY_HOTWORDS).to_owned()
}
pub fn dirty_script(name: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("{name} {}", t(L::DIRTY_SCRIPT)),
        UiLang::En => format!("{name}: {}", t(L::DIRTY_SCRIPT)),
    }
}

/// 退出确认的正文：未保存项列表 + 运行中提示。
pub fn quit_body(parts: &[String], running: bool) -> String {
    let mut out = String::new();
    if !parts.is_empty() {
        out.push_str(t(L::QUIT_UNSAVED_BODY));
        out.push_str(&parts.join(match ui_lang() {
            UiLang::Zh => "、",
            UiLang::En => ", ",
        }));
        out.push('\n');
    }
    if running {
        out.push_str(t(L::QUIT_RUNNING_BODY));
    }
    out
}

/// 队列顶部的阻止横幅：短原因 + 下一步。
pub fn queue_blocked(short: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("模型还没就绪（{short}）。先选择目录或下载权重，再开始。"),
        UiLang::En => {
            format!("Models are not ready ({short}). Choose a folder or download weights first.")
        }
    }
}

/// 指南第一步的短原因：带模型名，不搬 core 的整句文件名清单。
pub fn guide_model_short(label: &str, reason: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("{label} 未就绪（{reason}）"),
        UiLang::En => format!("{label} is not ready ({reason})"),
    }
}

/// `已保存 3 项` / `Saved 3 items`。
pub fn saved_all(n: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("{} {n} 项", t(L::SAVED_ALL)),
        UiLang::En if n == 1 => format!("{} 1 item", t(L::SAVED_ALL)),
        UiLang::En => format!("{} {n} items", t(L::SAVED_ALL)),
    }
}

/// 删除热词组前的正文：`词组「X」（4 个词）将被删除；保存热词后生效。`
pub fn hotword_delete_body(name: &str, n: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("词组「{name}」（{n} 个词）会被删除；保存热词后生效。"),
        UiLang::En => {
            format!("Group \"{name}\" ({n} words) will be deleted; save hotwords to apply.")
        }
    }
}

/// 状态栏/队列行稿件的脏标记：`243 行 · 未保存` / `243 lines · unsaved`。
pub fn script_unsaved(lines: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("{lines} 行 · {}", t(L::TR_UNSAVED)),
        UiLang::En => format!("{lines} lines · {}", t(L::TR_UNSAVED)),
    }
}

/// core 的模型错误（含“模型/权重”关键词）才需要收成短句；
/// 热词组的「还没有词」不是模型问题，原文要保留。
pub fn is_model_reason(reason: &str) -> bool {
    reason.contains("模型") || reason.contains("权重")
}

/// 状态栏引擎 chip 的尾词：为什么不行（两三个字），而不是整句错误。
pub fn engine_reason(reason: &str) -> &'static str {
    if reason.contains("不存在") {
        t(L::ENGINE_NO_MODEL)
    } else if reason.contains("不完整") || reason.contains("缺少") {
        t(L::ENGINE_MODEL_PARTIAL)
    } else {
        t(L::ENGINE_NOT_READY)
    }
}

/// `转写中 · 0.6B · 42%` / `Transcribing · 0.6B · 42%`（状态栏进度）。
pub fn status_running(label: &str, pct: u32) -> String {
    match ui_lang() {
        UiLang::Zh => format!("进行中 · {label} · {pct}%"),
        UiLang::En => format!("Working · {label} · {pct}%"),
    }
}

/// `文稿 · 4 行` / `Script · 4 lines`（队列行的文稿入口）。
/// 还没查过时的灰字：`当前版本 v2.0.0` / `Current version v2.0.0`。
///
/// 不能在检查之前就写「已是最新」——那是结论，不是事实。
pub fn update_current(version: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("{} {version}", t(L::UPDATE_CURRENT)),
        UiLang::En => format!("{} {version}", t(L::UPDATE_CURRENT)),
    }
}

/// 更新检查的结果文本（灰色那行）：`已是最新 · v2.0.0` / `Up to date · v2.0.0`。
pub fn update_latest(version: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("{} · {}", t(L::UPDATE_LATEST), version),
        UiLang::En => format!("{} · {}", t(L::UPDATE_LATEST), version),
    }
}

/// `发现新版本 v2.0.4` / `Update available v2.0.4`。
pub fn update_available(tag: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("{} {}", t(L::UPDATE_AVAILABLE), tag),
        UiLang::En => format!("{} {}", t(L::UPDATE_AVAILABLE), tag),
    }
}

/// 有新版本时那个主按钮：`下载 v2.0.4` / `Download v2.0.4`。
pub fn update_download(tag: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("下载 {tag}"),
        UiLang::En => format!("Download {tag}"),
    }
}

/// 检查失败时那句话：`无法检查更新：网络不可用或超时`。
///
/// 只接分类后的原因，不把 `reqwest` 的原始报错贴上来——那是日志的内容。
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

pub fn script_lines(lines: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("文稿 · {lines} 行"),
        UiLang::En => format!("Script · {lines} lines"),
    }
}

/// 源语言的界面名字：中文用产品原有的中文名，英文用引擎的英文名。
///
/// 不把 `lang.label` 直接搬到英文界面：那张表里「中文普通话」「粤语」
/// 是中文标签，英文用户读不懂。
pub fn source_language_label(id: &str, ui: UiLang) -> String {
    let Some(language) = oneasr_core::lang::source_language_by_id(id) else {
        return id.to_owned();
    };
    match ui {
        UiLang::Zh => language.label.to_owned(),
        UiLang::En => match id {
            "zh" => "Chinese (Mandarin)".to_owned(),
            _ => language.qwen.to_owned(),
        },
    }
}

/// 行内 chip 的短标签：中文用「中文/粤/EN」，英文用 `ZH/YUE/EN` 这种代码。
pub fn source_language_short(id: &str, ui: UiLang) -> String {
    let Some(language) = oneasr_core::lang::source_language_by_id(id) else {
        return id.to_uppercase();
    };
    match ui {
        UiLang::Zh => language.short.to_owned(),
        UiLang::En => language.id.to_uppercase(),
    }
}

/// `识别语言：中文普通话（点开选择）` / `Source language: Chinese Mandarin (open to choose)`。
pub fn queue_language(label: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("{}：{label}（点开选择）", t(L::QUEUE_LANG)),
        UiLang::En => format!("{}: {label} (open to choose)", t(L::QUEUE_LANG)),
    }
}

/// `已套用到 3 行` / `Applied to 3 rows`（应用到全部的一次性反馈）。
pub fn applied_to_all(n: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("已套用到 {n} 行"),
        UiLang::En if n == 1 => "Applied to 1 row".to_owned(),
        UiLang::En => format!("Applied to {n} rows"),
    }
}

/// `已清空 3 个任务` / `Cleared 3 tasks`（撤销条，只写事实）。
pub fn cleared_undo(n: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("已清空 {n} 个任务"),
        UiLang::En if n == 1 => "Cleared 1 task".to_owned(),
        UiLang::En => format!("Cleared {n} tasks"),
    }
}

/// `选择 {name}` / `Select {name}`（历史行勾选的可访问名）。
pub fn history_select(name: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("选择 {name}"),
        UiLang::En => format!("Select {name}"),
    }
}

/// `日志清空失败：…` / `Could not clear the log: …`。
pub fn log_clear_failed(reason: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("日志清空失败：{reason}"),
        UiLang::En => format!("Could not clear the log: {reason}"),
    }
}

/// `行数与时间轴对不上（{lines} 行 / {cues} 条）`，保存前就拒绝。
pub fn transcript_cue_mismatch(lines: usize, cues: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("行数与时间轴对不上（{lines} 行 / {cues} 条），先重新读取再改"),
        UiLang::En => format!(
            "Line count no longer matches the timings ({lines} lines / {cues} cues); reload first"
        ),
    }
}

/// `文稿保存失败：…` / `Could not save the script: …`。
/// 启动对齐前发现文稿没保存、且写回失败：任务不开始，原因说清楚。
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

/// `热词已保存，但设置未保存：…`（契约 #40 的半提交）。
pub fn half_commit_settings_failed(reason: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("热词已保存，但设置未保存：{reason}"),
        UiLang::En => format!("Hotwords saved, but settings were not: {reason}"),
    }
}

/// `设置已保存，但热词未保存：…`（另一半失败）。
pub fn half_commit_hotwords_failed(reason: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("设置已保存，但热词未保存：{reason}"),
        UiLang::En => format!("Settings saved, but hotwords were not: {reason}"),
    }
}

/// `3 条记录` / `3 records`。
pub fn history_count(n: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("{n} 条记录"),
        UiLang::En if n == 1 => "1 record".to_owned(),
        UiLang::En => format!("{n} records"),
    }
}

/// `已选 2 条` / `2 selected`。
pub fn history_selected(n: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("已选 {n} 条"),
        UiLang::En => format!("{n} selected"),
    }
}

/// `已导出 2 个文件（跳过 1 个）` / `Exported 2 files (1 skipped)`。
pub fn history_exported(written: usize, skipped: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("已导出 {written} 个文件（跳过 {skipped} 个）"),
        UiLang::En => format!("Exported {written} files ({skipped} skipped)"),
    }
}

/// `删除 2 条历史？` / `Delete 2 history entries?`。
pub fn history_delete_title(n: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("删除 {n} 条历史？"),
        UiLang::En => format!("Delete {n} history entries?"),
    }
}

/// `已删除 2 条历史` / `Removed 2 history entries`。
pub fn history_deleted(n: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("已删除 {n} 条历史"),
        UiLang::En => format!("Removed {n} history entries"),
    }
}

/// `{name}（当前组，点一下改名）` / `{name} (current group — click the name to rename)`。
pub fn hotword_rename_tip(name: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("{name}（当前组，点一下改名）"),
        UiLang::En => format!("{name} (current group — click the name to rename)"),
    }
}

/// `{name} · 12 个词` / `{name} · 12 words`。
pub fn hotword_group_words(name: &str, n: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("{name} · {n} 个词"),
        UiLang::En if n == 1 => format!("{name} · 1 word"),
        UiLang::En => format!("{name} · {n} words"),
    }
}

/// `12 个词` / `12 words`。
pub fn hotword_words(n: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("{n} 个词"),
        UiLang::En if n == 1 => "1 word".to_owned(),
        UiLang::En => format!("{n} words"),
    }
}

/// `删除热词 xxx` / `Delete hotword xxx`（每一行的删除按钮 label）。
pub fn hotword_delete(word: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("删除热词 {word}"),
        UiLang::En => format!("Delete hotword {word}"),
    }
}

/// `组 3` / `Group 3`（新建词组时的默认名）。
pub fn hotword_default_group(n: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("组 {n}"),
        UiLang::En => format!("Group {n}"),
    }
}

/// `已配对 2 份文稿` / `2 scripts paired`（同一次拖入里既有媒体又有文稿时）。
pub fn script_paired(n: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("已配对 {n} 份文稿"),
        UiLang::En if n == 1 => "1 script paired".to_owned(),
        UiLang::En => format!("{n} scripts paired"),
    }
}

/// `已加入 2 个任务` / `2 tasks added`（英文单数：`1 task added`）。
pub fn tasks_added(n: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("已加入 {n} 个任务"),
        UiLang::En if n == 1 => "1 task added".to_owned(),
        UiLang::En => format!("{n} tasks added"),
    }
}

/// `3 个任务 · 1 待处理 · 1 进行中 · 1 完成` / `3 tasks · 1 pending · 1 running · 1 done`。
///
/// **只写非零的那几项**：一个待处理的任务不该读成"1 个任务 · 1 待处理 · 0 进行中 ·
/// 0 完成"—— 后面两个 0 是拿模板填空，不是信息。总数与至少一项状态仍然保留。
pub fn queue_summary(total: usize, pending: usize, running: usize, done: usize) -> String {
    let parts: Vec<String> = match ui_lang() {
        UiLang::Zh => {
            let mut v = vec![format!("{total} 个任务")];
            if pending > 0 {
                v.push(format!("{pending} 待处理"));
            }
            if running > 0 {
                v.push(format!("{running} 进行中"));
            }
            if done > 0 {
                v.push(format!("{done} 完成"));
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
            if running > 0 {
                v.push(format!("{running} running"));
            }
            if done > 0 {
                v.push(format!("{done} done"));
            }
            v
        }
    };
    parts.join(" · ")
}

/// `转写启动失败：{err}` / `Failed to start: {err}`。
pub fn start_failed(err: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("启动失败：{err}"),
        UiLang::En => format!("Failed to start: {err}"),
    }
}

/// `0.6B 下载完成` / `0.6B downloaded`。
pub fn model_download_done(label: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("{label} 下载完成"),
        UiLang::En => format!("{label} downloaded"),
    }
}

/// `开始下载 0.6B` / `Downloading 0.6B`。
pub fn model_download_start(label: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("开始下载 {label}"),
        UiLang::En => format!("Downloading {label}"),
    }
}

/// `下载中 · 42%` / `Downloading · 42%`。
pub fn download_progress(pct: u32) -> String {
    match ui_lang() {
        UiLang::Zh => format!("下载中 · {pct}%"),
        UiLang::En => format!("Downloading · {pct}%"),
    }
}

/// `4 行 · 146 字` / `4 lines · 146 chars`。
pub fn transcript_size(lines: usize, chars: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("{lines} 行 · {chars} 字"),
        UiLang::En if lines == 1 && chars == 1 => "1 line · 1 char".to_owned(),
        UiLang::En if lines == 1 => format!("1 line · {chars} chars"),
        UiLang::En if chars == 1 => format!("{lines} lines · 1 char"),
        UiLang::En => format!("{lines} lines · {chars} chars"),
    }
}

/// `12.3 字/秒` / `12.3 chars/s`。
pub fn transcript_rate(rate: f64, cjk: bool) -> String {
    match (ui_lang(), cjk) {
        (UiLang::Zh, true) => format!("{rate:.1} 字/秒"),
        (UiLang::Zh, false) => format!("{rate:.1} 词/秒"),
        (UiLang::En, true) => format!("{rate:.1} chars/s"),
        (UiLang::En, false) => format!("{rate:.1} words/s"),
    }
}

/// `已选 2 种（SRT / TXT / ASS 至少一种）` / `2 selected (at least one of SRT / TXT / ASS)`。
pub fn guide_formats(n: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("已选 {n} 种（SRT / TXT / ASS 至少一种）"),
        UiLang::En => format!("{n} selected (at least one of SRT / TXT / ASS)"),
    }
}

/// `已经完成 3 个任务` / `3 tasks finished`。
pub fn guide_done(n: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("已经完成 {n} 个任务"),
        UiLang::En => format!("{n} tasks finished"),
    }
}

/// `Qwen3-ASR-0.6B · omniASR-CTC-300M 已就绪`
/// / `Qwen3-ASR-0.6B · omniASR-CTC-300M ready`（指南屏 ① 通过时）。
pub fn guide_models_ready(asr: &str, aligner: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("{asr} · {aligner} 已就绪"),
        UiLang::En => format!("{asr} · {aligner} ready"),
    }
}

/// `Qwen3-ASR-0.6B 未就绪` / `Qwen3-ASR-0.6B not ready`。
/// `今年只有 2 天有记录` / `Only 2 active days this year`。
pub fn stats_low_data(days: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("今年只有 {days} 天有记录"),
        UiLang::En => format!("Only {days} active days this year"),
    }
}

/// 整批结束后的那一句：`节省 3 分 · 4 个任务（3 成功 / 1 失败）`。
pub fn batch_summary(saved: &str, total: usize, ok: usize, err: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("节省 {saved} · {total} 个任务（{ok} 成功 / {err} 失败）"),
        UiLang::En => format!("Saved {saved} · {total} tasks ({ok} ok / {err} failed)"),
    }
}

/// `11 月 6 日 · 3 个任务 · 2 分` / `Nov 6 · 3 tasks · 2 m`。
pub fn stats_day(day: &str, tasks: usize, took: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("{day} · {tasks} 个任务 · {took}"),
        UiLang::En => format!("{day} · {tasks} tasks · {took}"),
    }
}

/// `11 月 6 日 · 无任务` / `Nov 6 · no tasks`。
pub fn stats_day_empty(day: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("{day} · 无任务"),
        UiLang::En => format!("{day} · no tasks"),
    }
}

/// `2026 年` / `2026`。
pub fn stats_year(year: i32) -> String {
    match ui_lang() {
        UiLang::Zh => format!("{year} 年"),
        UiLang::En => format!("{year}"),
    }
}

/// `3 天` / `3 days`。
pub fn stats_days(n: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("{n} 天"),
        UiLang::En if n == 1 => "1 day".to_owned(),
        UiLang::En => format!("{n} days"),
    }
}

/// `11-06 · 54 分` / `11-06 · 54m`（年度摘要里的“最忙一天”）。
pub fn stats_best_day(day: &str, took: &str) -> String {
    format!("{day} · {took}")
}

/// `自 2026-11-06 起 · 活跃 3 天` / `Since 2026-11-06 · 3 active days`（顶条数据范围）。
pub fn stats_range(first_day: &str, active: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("自 {first_day} 起 · 活跃 {active} 天"),
        UiLang::En => format!("Since {first_day} · {active} active days"),
    }
}

/// 热力图上的月份刻度：`11 月` / `Nov`。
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

/// 星期名（0 = 周一）：`周一` / `Mon`。
pub fn stats_weekday(ix: usize) -> &'static str {
    const ZH: [&str; 7] = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];
    const EN: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    match ui_lang() {
        UiLang::Zh => ZH[ix.min(6)],
        UiLang::En => EN[ix.min(6)],
    }
}

/// 星期短刻度（热力图左侧）：`一` / `M`。
pub fn stats_week_tick(ix: usize) -> &'static str {
    const ZH: [&str; 7] = ["一", "", "三", "", "五", "", ""];
    const EN: [&str; 7] = ["M", "", "W", "", "F", "", ""];
    match ui_lang() {
        UiLang::Zh => ZH[ix.min(6)],
        UiLang::En => EN[ix.min(6)],
    }
}

/// `1 小时` / `1 h`（图表坐标轴用，不带 0 分）。
pub fn duration_h(h: u64) -> String {
    match ui_lang() {
        UiLang::Zh => format!("{h} 小时"),
        UiLang::En => format!("{h} h"),
    }
}

/// `1 小时 5 分` / `1 h 5 m`；`5 分` / `5 m`；`7 秒` / `7 s`。
pub fn duration_hm(h: u64, m: u64) -> String {
    match ui_lang() {
        UiLang::Zh => format!("{h} 小时 {m} 分"),
        UiLang::En => format!("{h} h {m} m"),
    }
}

/// `5 分` / `5 m`。
pub fn duration_m(m: u64) -> String {
    match ui_lang() {
        UiLang::Zh => format!("{m} 分"),
        UiLang::En => format!("{m} m"),
    }
}

/// `7 秒` / `7 s`。
pub fn duration_s(s: u64) -> String {
    match ui_lang() {
        UiLang::Zh => format!("{s} 秒"),
        UiLang::En => format!("{s} s"),
    }
}

/// 两个名字（热词组）在列表里的显示宽度有限：超过这个字符数就截断。
/// 完整名字由悬停提示给出，不靠压缩字号。
pub fn chip_truncate(name: &str, max: usize) -> String {
    let mut out = String::new();
    for (ix, ch) in name.chars().enumerate() {
        if ix == max {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

/// `用时 1:05` / `took 1:05`（队列行完成后的第二条事实）。
pub fn elapsed(label: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("用时 {label}"),
        UiLang::En => format!("took {label}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oneasr_core::update::UpdateError;

    /// 失败文案只给人话，不贴 reqwest 原始报错；两种语言都要能读。
    /// 断骨：把 `UpdateError::RateLimit` 那臂改回 `reason.to_string()`，第二条变红。
    #[test]
    fn update_failures_are_short_sentences() {
        let zh = update_failed(&UpdateError::Network, UiLang::Zh);
        let en = update_failed(&UpdateError::RateLimited, UiLang::En);
        assert!(zh.contains("网络不可用"), "{zh}");
        assert!(en.contains("too many requests"), "{en}");
        let http = update_failed(&UpdateError::Http(503), UiLang::Zh);
        assert!(http.contains("503"), "{http}");
        // 不能把内部英文短语（日志口径）漏到界面上。
        assert!(!zh.contains("network unavailable"), "{zh}");
        assert!(!http.contains("GitHub responded"), "{http}");
    }

    /// 只有模型/权重类错误才收短句；空热词组的原因要原样留着。
    #[test]
    fn model_reason_is_scoped() {
        assert!(is_model_reason("语音识别模型文件不完整: 缺少 x"));
        assert!(is_model_reason("对齐 权重不在位"));
        assert!(!is_model_reason("热词组「组 2」还没有词"));
    }

    /// 引擎原因的归类只看关键字，不看整句：core 的完整错误会带着
    /// 「语音识别/对齐」前缀，状态栏放不下，也不该重复 chip 标签。
    #[test]
    fn engine_reason_maps_keywords() {
        assert_eq!(
            engine_reason("语音识别 模型目录不存在: D:/models"),
            t(L::ENGINE_NO_MODEL)
        );
        assert_eq!(
            engine_reason("对齐 权重不完整: 缺少 model.safetensors"),
            t(L::ENGINE_MODEL_PARTIAL)
        );
        assert_eq!(engine_reason("端口被占用"), t(L::ENGINE_NOT_READY));
    }

    /// 显式传语言，不读全局 —— 两个分支都要过一遍，避免只有中文侧被验到。
    #[test]
    fn duration_helpers_pair_up() {
        assert_eq!(
            match UiLang::En {
                UiLang::Zh => duration_hm(1, 5),
                UiLang::En => format!("{h} h {m} m", h = 1, m = 5),
            },
            "1 h 5 m"
        );
        assert_eq!(
            match UiLang::Zh {
                UiLang::Zh => duration_s(7),
                UiLang::En => unreachable!(),
            },
            "7 秒"
        );
    }

    /// 英文界面不能用中文标签，中文界面也不能被英文覆盖。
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
}

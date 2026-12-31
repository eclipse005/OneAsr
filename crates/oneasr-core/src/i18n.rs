use std::sync::atomic::{AtomicU8, Ordering};

pub const UI_LANGUAGE_SYSTEM: &str = "system";

pub const UI_LANGUAGE_ZH: &str = "zh";

pub const UI_LANGUAGE_EN: &str = "en";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UiLang {
    #[default]
    Zh,
    En,
}

impl UiLang {
    pub fn from_code(code: &str) -> UiLang {
        let lower = code.to_ascii_lowercase();
        if lower.starts_with("zh") {
            UiLang::Zh
        } else {
            UiLang::En
        }
    }

    pub fn setting_value(self) -> &'static str {
        match self {
            UiLang::Zh => UI_LANGUAGE_ZH,
            UiLang::En => UI_LANGUAGE_EN,
        }
    }
}

static UI_LANG: AtomicU8 = AtomicU8::new(0);

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static SCOPED_UI_LANG: std::cell::Cell<Option<UiLang>> = const { std::cell::Cell::new(None) };
}

/// 与测试数据目录一样，每个 GUI 用例有自己的语言。重复初始化保留当前选择。
#[cfg(any(test, feature = "test-support"))]
pub fn enable_scoped_ui_lang() {
    SCOPED_UI_LANG.set(Some(ui_lang()));
}

pub fn set_ui_lang(lang: UiLang) {
    #[cfg(any(test, feature = "test-support"))]
    if SCOPED_UI_LANG.get().is_some() {
        SCOPED_UI_LANG.set(Some(lang));
        return;
    }
    UI_LANG.store(lang as u8, Ordering::Relaxed);
}

pub fn ui_lang() -> UiLang {
    #[cfg(any(test, feature = "test-support"))]
    if let Some(lang) = SCOPED_UI_LANG.get() {
        return lang;
    }
    if UI_LANG.load(Ordering::Relaxed) == UiLang::En as u8 {
        UiLang::En
    } else {
        UiLang::Zh
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Str {
    pub zh: &'static str,
    pub en: &'static str,
}

impl Str {
    pub const fn new(zh: &'static str, en: &'static str) -> Self {
        Self { zh, en }
    }

    pub fn get(self, lang: UiLang) -> &'static str {
        match lang {
            UiLang::Zh => self.zh,
            UiLang::En => self.en,
        }
    }
}

pub fn t(s: Str) -> &'static str {
    match ui_lang() {
        UiLang::Zh => s.zh,
        UiLang::En => s.en,
    }
}

pub fn normalize_ui_language(value: &str) -> String {
    match value.trim().to_ascii_lowercase().as_str() {
        "zh" | "zh-cn" | "zh-hans" => UI_LANGUAGE_ZH.into(),
        "en" => UI_LANGUAGE_EN.into(),
        _ => UI_LANGUAGE_SYSTEM.into(),
    }
}

pub fn detect_system_lang() -> UiLang {
    match system_lang_code() {
        Some(code) => UiLang::from_code(&code),
        None => UiLang::Zh,
    }
}

pub const ROLE_ASR: Str = Str::new("语音识别", "ASR");

pub const ROLE_ALIGNER: Str = Str::new("时间轴", "Aligner");

pub const ROLE_HOTWORD: Str = Str::new("热词模型", "Hotword model");

pub fn hotword_group_empty(name: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("热词组「{name}」还没有词，先加词或换一个组"),
        UiLang::En => {
            format!("Hotword group \"{name}\" is empty — add words or pick another group")
        }
    }
}

pub const HOTWORD_GROUP_DEFAULT: Str = Str::new("默认", "Default");

pub const HOTWORD_GROUP_UNNAMED: Str = Str::new("未命名", "Untitled");

pub fn hotword_group_placeholder(lang: UiLang, is_default: bool) -> &'static str {
    let s = if is_default {
        HOTWORD_GROUP_DEFAULT
    } else {
        HOTWORD_GROUP_UNNAMED
    };
    match lang {
        UiLang::Zh => s.zh,
        UiLang::En => s.en,
    }
}

pub const LOCAL_TIMELINE_MISSING: Str =
    Str::new("时间轴结果没有生成", "The timeline result was not produced");
pub const LOCAL_REALIGN_MISMATCH: Str = Str::new(
    "重新对齐后的分条与所选不一致，已丢弃",
    "Realigned cues do not match the selection; discarded",
);
pub const LOCAL_REALIGN_TEXT_CHANGED: Str = Str::new(
    "重新对齐改动了正文，已丢弃",
    "Realignment changed the cue text; discarded",
);
pub const LOCAL_REALIGN_BAD_TIME: Str = Str::new(
    "重新对齐后的时间无效，已丢弃",
    "Realignment produced invalid timing; discarded",
);
pub const LOCAL_EMPTY_RANGE: Str = Str::new("选区时间段为空", "The selected time range is empty");
pub const LOCAL_NO_CUES: Str = Str::new(
    "选区内没有生成字幕条目",
    "No subtitle cues generated in the selected range",
);
pub const LOCAL_NO_SELECTION: Str = Str::new("没有选中字幕条目", "No subtitle cues selected");
pub const LOCAL_NO_TEXT: Str = Str::new("选区没有可用的正文", "The selected cues have no text");
pub const LOCAL_NO_MEDIA: Str = Str::new("找不到媒体文件", "Media file not found");
pub const LOCAL_NO_AUDIO: Str = Str::new(
    "选区时间段内没有音频",
    "No audio in the selected time range",
);
pub const LOCAL_CONVERT_FAILED: Str = Str::new("媒体转换失败", "Could not convert the media");
pub const ERR_IO: Str = Str::new("I/O 错误", "I/O error");
pub const ERR_MEDIA: Str = Str::new("音频处理错误", "Audio processing error");
pub const ERR_CANCELLED: Str = Str::new("已取消", "Cancelled");

pub const ERR_EMPTY_ALIGNMENT: Str =
    Str::new("时间轴结果为空", "Word list is empty after alignment");

pub const ERR_EMPTY_TRANSCRIPT: Str = Str::new("文稿是空的", "Transcript is empty");

pub const ERR_TRANSCRIPT_NO_CUES: Str = Str::new(
    "字幕文件里没有可用的字幕行",
    "Subtitle file has no usable subtitle lines",
);
pub const ERR_TRANSCRIPT_REQUIRES_TIMED_OUTPUT: Str = Str::new(
    "文稿匹配需要至少启用 SRT、VTT、ASS 或 LRC 输出",
    "Transcript matching requires SRT, VTT, ASS, or LRC output",
);
pub const ERR_EMPTY_SENTENCE_BOUNDARY: Str = Str::new(
    "断句后字幕为空",
    "Subtitle is empty after sentence segmentation",
);

pub const ERR_EMPTY_TXT_BODY: Str = Str::new(
    "转写结果为空，没有可写出的文本",
    "Transcription is empty; there is no text to write",
);
pub const ERR_READ_DURATION: Str = Str::new(
    "无法读取转码后音频时长",
    "Cannot read the converted audio duration",
);
pub const ERR_NO_OUTPUT_FORMAT: Str = Str::new("未启用任何输出格式", "No output format is enabled");

pub fn empty_transcribe(n: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("语音识别未产生任何有效文本（共 {n} 段）"),
        UiLang::En => format!("Transcription produced no usable text ({n} segments)"),
    }
}

pub fn load_asr_failed(e: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("加载语音识别模型失败: {e}"),
        UiLang::En => format!("Failed to load the ASR model: {e}"),
    }
}

pub fn load_aligner_failed(e: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("加载时间轴模型失败: {e}"),
        UiLang::En => format!("Failed to load the aligner model: {e}"),
    }
}

pub fn load_rough_asr_failed(e: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("加载热词模型失败: {e}"),
        UiLang::En => format!("Failed to load the hotword model: {e}"),
    }
}

pub fn transcribe_chunk(i: usize, e: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("转写失败 chunk {i}: {e}"),
        UiLang::En => format!("Transcription failed for chunk {i}: {e}"),
    }
}

pub fn align_chunk(i: usize, inner: &str, e: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("生成时间轴失败 chunk {i}（{inner}）: {e}"),
        UiLang::En => format!("Alignment failed for chunk {i} ({inner}): {e}"),
    }
}

pub fn model_incomplete(role: Str, missing: &str, dir: &str) -> String {
    let name = t(role);
    match ui_lang() {
        UiLang::Zh => format!("{name}模型文件不完整（{missing}）: {dir}"),
        UiLang::En => format!("{name} model files are incomplete ({missing}): {dir}"),
    }
}

pub fn language_not_supported_by_model(language: &str, model: &str) -> String {
    match ui_lang() {
        UiLang::Zh => {
            format!("「{language}」不在 {model} 支持的语种里：换一个语言，或在设置里换模型")
        }
        UiLang::En => format!(
            "\"{language}\" is not supported by {model} — pick another language or switch models in settings"
        ),
    }
}

pub fn asr_batch_short(got: usize, want: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("批转写返回 {got} 段，期望 {want} 段"),
        UiLang::En => format!("batch transcription returned {got} segments, expected {want}"),
    }
}

pub fn asr_span_incomplete(start: f64, end: f64) -> String {
    match ui_lang() {
        UiLang::Zh => format!(
            "{start:.0}–{end:.0}s 这段解码不完整（复读截断），切成小块也救不回来；该段字幕可能漏字"
        ),
        UiLang::En => format!(
            "{start:.0}–{end:.0}s decoded incompletely (repetition cut-off); smaller windows did not \
             recover it, so this span may be missing lines"
        ),
    }
}

pub fn asr_chunk_skipped(start: f64, end: f64, reason: &str) -> String {
    match ui_lang() {
        UiLang::Zh => {
            format!("{start:.0}–{end:.0}s 这段转写失败，已跳过继续处理（可能漏字）: {reason}")
        }
        UiLang::En => {
            format!(
                "Transcription failed for {start:.0}–{end:.0}s; skipped to continue (lines may be missing): {reason}"
            )
        }
    }
}

pub fn asr_chunks_skipped_more(extra: usize, total: usize) -> String {
    match ui_lang() {
        UiLang::Zh => {
            format!("另有 {extra} 处转写异常已跳过或降级（本阶段共 {total} 处），详见日志")
        }
        UiLang::En => {
            format!(
                "{extra} additional transcription issue(s) skipped or degraded ({total} total in this stage); see logs"
            )
        }
    }
}

pub fn asr_all_chunks_failed(failed: usize, total: usize, first_error: &str) -> String {
    match ui_lang() {
        UiLang::Zh => {
            format!(
                "全部 {total} 段中有 {failed} 处转写失败，未获得可用文本；首个错误: {first_error}"
            )
        }
        UiLang::En => {
            format!(
                "{failed} transcription error(s) across {total} segment(s) left no usable text; first error: {first_error}"
            )
        }
    }
}

pub fn asr_hotword_retry_skipped(start: f64, end: f64, reason: &str) -> String {
    match ui_lang() {
        UiLang::Zh => {
            format!("{start:.0}–{end:.0}s 去热词重试失败，保留原结果继续切分恢复: {reason}")
        }
        UiLang::En => {
            format!(
                "Hotword-free retry failed for {start:.0}–{end:.0}s; keeping initial text and continuing recovery: {reason}"
            )
        }
    }
}

pub fn align_chunk_fallback(start: f64, end: f64) -> String {
    match ui_lang() {
        UiLang::Zh => {
            format!(
                "{start:.0}–{end:.0}s 时间轴对齐失败或返回空，已按整段粗时间保留文字（精度较低）"
            )
        }
        UiLang::En => {
            format!(
                "Alignment failed or returned empty for {start:.0}–{end:.0}s; kept text with whole-span timing (lower precision)"
            )
        }
    }
}

pub fn align_chunks_fallback_more(extra: usize, total: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("另有 {extra} 段已降级为整段粗时间（本阶段共 {total} 段），详见日志"),
        UiLang::En => {
            format!(
                "{extra} additional segment(s) fell back to whole-span timing ({total} total in this stage); see logs"
            )
        }
    }
}

pub fn burn_skipped_txt_only() -> String {
    match ui_lang() {
        UiLang::Zh => "未导出带时间轴的字幕格式，已跳过自动导出字幕视频（TXT 已保留）".into(),
        UiLang::En => {
            "No timed subtitle format was exported; skipped subtitled video export (TXT preserved)"
                .into()
        }
    }
}

pub fn burn_skipped_no_cues() -> String {
    match ui_lang() {
        UiLang::Zh => "没有可导出的字幕条目，已跳过导出视频（已导出字幕不受影响）".into(),
        UiLang::En => {
            "No subtitle cues to export; skipped video export (exported subtitles preserved)".into()
        }
    }
}

pub fn burn_ffmpeg_unavailable() -> String {
    match ui_lang() {
        UiLang::Zh => "当前环境暂不支持导出字幕视频，已跳过（字幕文件已正常保存）".into(),
        UiLang::En => {
            "Video export isn't available right now; skipped (subtitle files were saved)".into()
        }
    }
}

pub fn burn_retrying_cpu() -> String {
    match ui_lang() {
        UiLang::Zh => "硬件加速暂不可用，正在改用 CPU 重新导出".into(),
        UiLang::En => "Hardware acceleration unavailable; retrying on CPU".into(),
    }
}

pub fn burn_saving() -> String {
    match ui_lang() {
        UiLang::Zh => "正在保存视频".into(),
        UiLang::En => "Saving video".into(),
    }
}

pub fn burn_auto_failed() -> String {
    match ui_lang() {
        UiLang::Zh => "字幕视频导出失败，字幕文件已保留。".into(),
        UiLang::En => "Subtitled video export failed. Subtitle files were saved.".into(),
    }
}

pub fn transcript_refine_fallback(failed: usize, total: usize) -> String {
    match ui_lang() {
        UiLang::Zh => {
            format!("文稿精修对齐有 {failed}/{total} 块失败，已回落到粗对齐时间（精度较低）")
        }
        UiLang::En => format!(
            "{failed} of {total} refined transcript blocks failed; fell back to rough timing"
        ),
    }
}

pub fn model_dir_missing(role: Str, dir: &std::path::Path) -> String {
    let name = t(role);
    match ui_lang() {
        UiLang::Zh => format!("{name} 模型目录不存在: {}", dir.display()),
        UiLang::En => format!("{name} model folder not found: {}", dir.display()),
    }
}

pub fn file_missing(name: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("{name}（不存在）"),
        UiLang::En => format!("{name} (missing)"),
    }
}

pub fn file_size_mismatch(name: &str, actual: u64, expected: u64) -> String {
    match ui_lang() {
        UiLang::Zh => format!("{name}（{actual}/{expected} 字节）"),
        UiLang::En => format!("{name} ({actual}/{expected} bytes)"),
    }
}

pub fn missing_summary(names: &str, total: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("{names}… (共 {total} 项)"),
        UiLang::En => format!("{names}… ({total} in total)"),
    }
}

pub fn gpu_failed_retry_cpu() -> String {
    match ui_lang() {
        UiLang::Zh => {
            "显卡出错（设备丢失或显存不足），已自动改用 CPU 重跑本次任务（速度明显变慢）".into()
        }
        UiLang::En => {
            "The GPU failed (device lost or out of VRAM); re-running this task on CPU (much slower)"
                .into()
        }
    }
}

pub fn device_spec_invalid(spec: &str, e: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("ONEASR_DEVICE 无效（{spec}）: {e}"),
        UiLang::En => format!("Invalid ONEASR_DEVICE ({spec}): {e}"),
    }
}

pub fn device_spec_gpu_is_not_an_adapter() -> &'static str {
    match ui_lang() {
        UiLang::Zh => "「gpu」是后端而不是适配器名；请用 auto、cpu、vulkan:1、#1 或适配器名子串",
        UiLang::En => {
            "`gpu` is a backend, not an adapter name — use auto, cpu, vulkan:1, #1 or an adapter name"
        }
    }
}

pub fn audio_path_not_utf8() -> &'static str {
    match ui_lang() {
        UiLang::Zh => "音频路径非 UTF-8",
        UiLang::En => "Audio path is not valid UTF-8",
    }
}

pub fn aligner_busy() -> &'static str {
    match ui_lang() {
        UiLang::Zh => "时间轴模型被占用",
        UiLang::En => "The aligner is busy",
    }
}

pub fn no_gpu_detected() -> String {
    match ui_lang() {
        UiLang::Zh => "未检测到可用 GPU（需要已安装的显卡驱动）".into(),
        UiLang::En => "No usable GPU detected (an installed graphics driver is required)".into(),
    }
}

pub fn gpu_forced_but_unavailable(e: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("{e}。GPU 加速需要已安装的显卡驱动；或在设置中改用 CPU"),
        UiLang::En => format!(
            "{e}. GPU acceleration requires an installed graphics driver; or switch to CPU in Settings"
        ),
    }
}

pub fn asr_gpu_load_failed(e: &str, probe_hint: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!(
            "加载语音识别模型失败: {e}{probe_hint}\n\
             请检查：1) 显卡驱动已安装并更新；2) 关闭占用 GPU 的程序后重试。\
             或在设置中将后端改为 CPU"
        ),
        UiLang::En => format!(
            "Failed to load the ASR model: {e}{probe_hint}\n\
             Check: 1) the graphics driver is installed and up to date; 2) close other apps \
             using the GPU and retry. Or switch the backend to CPU in Settings"
        ),
    }
}

pub fn gpu_probe_hint(gpu: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("（{gpu}）"),
        UiLang::En => format!(" ({gpu})"),
    }
}

pub fn transcript_read_failed(path: &std::path::Path, e: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("读不了 {}: {e}", path.display()),
        UiLang::En => format!("Cannot read {}: {e}", path.display()),
    }
}

pub fn transcript_extension_unsupported(path: &std::path::Path) -> String {
    match ui_lang() {
        UiLang::Zh => format!("不是支持的文稿格式: {}", path.display()),
        UiLang::En => format!("Unsupported transcript format: {}", path.display()),
    }
}

pub fn transcript_encoding_unknown(path: &std::path::Path) -> String {
    match ui_lang() {
        UiLang::Zh => format!(
            "看不懂 {} 的编码：既不是 UTF-8，也不是 GBK/GB18030；内容也可能已损坏；请用 UTF-8 另存后重试",
            path.display()
        ),
        UiLang::En => format!(
            "Cannot decode {}: it is neither UTF-8 nor GBK/GB18030, or the content is damaged; re-save it as UTF-8 and retry",
            path.display()
        ),
    }
}

pub fn transcript_utf32_unsupported(path: &std::path::Path) -> String {
    match ui_lang() {
        UiLang::Zh => format!("{} 是 UTF-32 编码，不支持；请另存为 UTF-8", path.display()),
        UiLang::En => format!(
            "{} is UTF-32, which is not supported; re-save it as UTF-8",
            path.display()
        ),
    }
}

pub fn transcript_not_text(path: &std::path::Path) -> String {
    match ui_lang() {
        UiLang::Zh => format!("{} 不像文本文件（里面有 NUL 字节）", path.display()),
        UiLang::En => format!(
            "{} does not look like a text file (it contains NUL bytes)",
            path.display()
        ),
    }
}

pub fn dl_file_retries_exhausted(file: &str, msg: &str, n: u32) -> String {
    match ui_lang() {
        UiLang::Zh => format!("{file}: {msg}（已尝试 {n} 次，可再次点击下载续传）"),
        UiLang::En => format!("{file}: {msg} (tried {n} times — click download again to resume)"),
    }
}

pub fn dl_size_mismatch(name: &str, actual: u64, expected: u64) -> String {
    file_size_mismatch(name, actual, expected)
}

pub fn dl_files_missing(list: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("文件缺失或损坏: {list}"),
        UiLang::En => format!("Missing or corrupted files: {list}"),
    }
}

pub fn dl_resume_rejected() -> String {
    match ui_lang() {
        UiLang::Zh => "服务器拒绝断点续传（HTTP 416），已重置".into(),
        UiLang::En => "Server rejected resume (HTTP 416) — restarted".into(),
    }
}

pub fn dl_resume_offset_invalid() -> String {
    match ui_lang() {
        UiLang::Zh => "服务器返回了错误的续传偏移，已重置".into(),
        UiLang::En => "Server returned a wrong resume offset — restarted".into(),
    }
}

pub fn dl_incomplete(have: u64, expected: u64) -> String {
    match ui_lang() {
        UiLang::Zh => format!("文件不完整（{have}/{expected} 字节）"),
        UiLang::En => format!("File incomplete ({have}/{expected} bytes)"),
    }
}

pub fn dl_sha256_reset() -> String {
    match ui_lang() {
        UiLang::Zh => "SHA-256 校验失败，已删除并重新下载".into(),
        UiLang::En => "SHA-256 mismatch — deleted and re-downloading".into(),
    }
}

pub fn not_an_asr_model(name: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("「{name}」不是语音识别模型"),
        UiLang::En => format!("\"{name}\" is not a speech recognition model"),
    }
}

pub fn not_an_aligner_model(name: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("「{name}」不是时间轴模型"),
        UiLang::En => format!("\"{name}\" is not an alignment model"),
    }
}

pub fn settings_no_writable_dir(reason: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("找不到可写的数据目录（{reason}），设置未保存"),
        UiLang::En => {
            format!("Cannot find a writable data directory ({reason}) — settings were not saved")
        }
    }
}

pub fn cli_no_srt_warning() -> &'static str {
    match ui_lang() {
        UiLang::Zh => {
            "warning: --no-srt 需要配合 --txt / --vtt / --ass / --lrc（或 JSON 输出）；已保留 SRT 输出"
        }
        UiLang::En => {
            "warning: --no-srt requires --txt, --vtt, --ass, --lrc (or JSON output); SRT output stays enabled"
        }
    }
}

pub fn cli_help() -> &'static str {
    match ui_lang() {
        UiLang::Zh => CLI_HELP_ZH,
        UiLang::En => CLI_HELP_EN,
    }
}

const CLI_HELP_EN: &str = "\
oneasr-cli — headless Qwen ASR + ForcedAligner pipeline

Usage:
  oneasr-cli transcribe --input <media> [options]
  oneasr-cli asr-chunk  --wav <16k.wav> --start <sec> --end <sec> [options]
  oneasr-cli render     --timeline <{stem}.timeline.json> [options]
  oneasr-cli align      --audio <media> --text <transcript> [options]
  oneasr-cli transcript inspect --input <transcript> [--audio-seconds <n>] [--json]
  oneasr-cli transcript split   --input <transcript> [--lang <code>] [--preset <id>] [--json]
  oneasr-cli transcript polish  --input <transcript> [--audio-seconds <n>] [--json]
  oneasr-cli download   --model <id> [--app-root <dir>] [--data-root <dir>]
  oneasr-cli status     [--app-root <dir>] [--data-root <dir>] [--json]
  oneasr-cli probe      --input <media> [--json]

Commands:
  transcribe   Full pipeline → {data-root}/output/{stem}.srt by default  (alias: run, pipeline)
  asr-chunk    ASR only for one time range (hallucination / length debug)
  render       Re-present a measured timeline. No models, no ffmpeg, no audio
  align        Audio + YOUR transcript → subtitles. Skips recognition entirely;
               the transcript's own line breaks become the subtitle lines
               (one line = one cue). Forced to the CTC aligner, which takes the
               whole file in one pass
  transcript   Read / summarize / smart-split / beautify a transcript without
               running the pipeline; used by the GUI before alignment. Your text
               is the subtitle text: alignment only adds timestamps, so any
               beautifying is done HERE, on the transcript, and never after it
  render       Re-present a measured timeline. No models, no ffmpeg, no audio:
               reads {stem}.timeline.json and writes a subtitle again
  download     Download one model (ASR / aligner / hotword) into its
               per-model path from settings.json, or {data-root}/models/<name>
               when no settings exist; already complete files are never
               downloaded twice
  status       Machine-readable state of this install: roots, the selected
               models, readiness (the same check_*_model_dir the pipeline uses),
               all 10 catalog entries, the media extensions OneAsr accepts, and
               whether a run can start
  probe        Size + duration + kind (audio/video/other) of one media file

status options:
  --app-root <dir>         App root (install dir; default: this exe's install dir)
  --data-root <dir>        Data dir holding settings.json / models/ (default: --app-root)
  --json                   Print ONE JSON object on stdout; human-readable lines go
                           to stderr. Shape (key order is not part of the contract):
                             version, app_root, data_root, models_root, output_dir,
                             backend, language, ui_language,
                             uses_native_timestamps,
                             available_languages: {ids, supports_auto},
                             media_exts: [\"wav\", \"mp3\", ...]  (lowercase, no
                                      dot; the same table probe's kind comes from),
                             transcript_exts: [\"txt\", \"srt\", \"vtt\", \"ass\"]
                                      (same table transcript reading / pairing uses),
                             models: {asr, aligner, sensevoice}
                                     each {id, dir, ready, error},
                             catalog: [{id, roles, dir, ready}]  (all 10 entries;
                                      roles = [asr] | [aligner] | ...),
                             can_start: {ok, reason}
                           ready is the one rule the pipeline uses; dir is resolved
                           exactly like transcribe resolves it; language / ui_language
                           are the resolved values (never \"system\").
                           media_exts is core's ONE list of audio/video extensions
                           (audio first, then video; deduplicated): build file
                           filters from it instead of keeping a second list.
                           Exits 0 even when can_start.ok is false: the verdict is
                           the field, not the exit code
  --language <code>        This row recognizes as <code>
  --asr <0.6b|1.7b|fluid|cohere|cohere-nano|sensevoice|dir>
                           Ask about this ASR model instead of the selected one
  --aligner <ctc|qwen>     Ask about this aligner instead of the selected one
  --asr-model-dir <dir>    Ask about this ASR directory for the selected model
  --aligner-model-dir <dir>
                           Ask about this aligner directory for the selected model
  --clean-mode             Ask with Fluid / Cohere clean speech mode enabled
  --no-native-timestamps   Ask with Fluid / Cohere built-in timestamps disabled
                           (require aligner)
  --transcript             This row matches a transcript: require SRT, VTT, ASS,
                           or LRC and ask about the CTC aligner
  --hotword-group <id|name>
                           This row uses that saved hotword group
  --hotwords <list>        This row uses this inline word list
  --txt / --vtt / --ass / --lrc / --no-srt
                           Same flags with the SAME meaning as transcribe: turn
                           TXT / VTT / ASS / LRC on, turn SRT off. Nothing is implied about the
                           other formats — SRT stays on unless --no-srt says
                           otherwise. Without any override the verdict is the global
                           settings.json one; with them it answers \"can THIS row
                           start?\", which is what a per-row shell gate asks

  --output-json / --beautify
                           Same flags as transcribe: ask with JSON subtitle
                           output / cue beautify enabled

probe options:
  --input <path>           Media file (required)
  --json                   Print ONE JSON object on stdout:
                             {\"input\":\"...\",\"size_bytes\":412460,
                              \"duration_sec\":9.35,\"kind\":\"audio\"}
                           duration_sec is null when probing fails (no ffmpeg,
                           unreadable container); kind is audio | video | other from
                           the extension tables in core -- other means the extension
                           is in neither table (a .txt is never reported as audio),
                           and the accepted set is status's media_exts. A file
                           whose metadata cannot be read exits non-zero with a
                           bilingual reason on stderr.
                           Without --json: three human-readable lines

transcribe options:
  --input <path>           Media file (required)
  --app-root <dir>         App root with bin/ffmpeg  (default: this exe's install dir)
  --data-root <dir>        Directory holding models/, output/, runs/ and settings.json
                           (default: --app-root; when the install dir is not writable
                           the platform user data dir is used instead)
  --language <code>        zh|en|yue|ja|ko|...  (default: zh)
  --chunk-seconds <30-180> VAD chunk target (default: 60)
  --backend <gpu|cpu|auto> Default: auto (GPU if a driver is present, else CPU)
  --asr <0.6b|1.7b|fluid|cohere|cohere-nano|sensevoice|dir>
                           Recognition model. A Qwen size (0.6b / 1.7b) takes that
                           size's fp16 or int8 form, fp16 first; fluid / fsp picks
                           Fluid Speech Pro (.nemo, 25 European languages, built-in
                           word timings); an exact directory name takes only that one.
                           Without the flag, settings.json's selection wins; with no
                           settings file, installed dirs are scanned (fp16 before int8)
  --asr-model-dir <dir>    Override this run's ASR directory (per-model config
                           from settings.json wins when the flag is absent)
  --clean-mode             Fluid / Cohere: enable clean speech mode (removes fillers)
  --no-native-timestamps   Fluid / Cohere: disable built-in word timings and run the
                           external aligner instead
  --vad-refine             Drop words in silence and clamp times to speech (default: settings.json)
  --no-vad-refine          Disable VAD refinement for this run (wins if both are given)
  --aligner <ctc|qwen>     Forced-aligner engine (settings.json selection when
                           the flag is absent; no settings -> scan the default
                           aligner first)
  --aligner-model-dir <dir>
                           Override this run's aligner directory
  --preset <short|standard|loose>
                           Subtitle length preset (default: standard)
  --max-new-tokens <n>     ASR decode ceiling, Qwen only (default: settings / 2048)
  --batch <1-32>           Segments transcribed together (default: 1). Raise
                           it for higher GPU utilization; VRAM grows with it.
                           A CPU run stays at one segment
  --output <path>          Copy the primary result (SRT, else TXT) to this path
  --output-dir <dir>       Directory for all enabled outputs (default: {data-root}/output).
                           With --save-next-to-source this is only the fallback
  --save-next-to-source    Write outputs next to the source media (GUI default)
  --txt                    Also write {stem}.txt (one sentence per line; split on
                           sentence punctuation, never on the subtitle timeline)
  --vtt                    Also write {stem}.vtt (WebVTT; web players and HLS)
  --ass                    Also write {stem}.ass (karaoke: a sweep per word / CJK char)
  --lrc                    Also write {stem}.lrc (standard LRC lyrics)
  --output-json            Also write {stem}.json (subtitle JSON; default: settings.json)
  --beautify               Polish cue text (punctuation; spaces beside Han
                           and English or digits, not beside punctuation;
                           default: settings.json)
  --no-srt                 Suppress the .srt file (requires --txt, --vtt, --ass, --lrc, or --output-json)
  --timeline               Also write the .timeline.json sidecar (default: off;
                           --no-timeline still accepted). With no timed output
                           left the aligner is not loaded at all
                           (--txt --no-srt = transcription only)
  --script <original|simplified|traditional>
                           Chinese output script for zh / yue (default: original)
  --words-json <path>      Write ForcedAligner word/char tokens + timestamps (JSON)
  --hotword-group <id|name>
                           Use a saved hotword group from {data-root}/hotword.json;
                           its terms are recalled per chunk and handed to the ASR
                           model as a hint (Chinese / English tasks only)
  --hotwords <list>        Word list given inline (comma / newline separated)
                           instead of a saved group
  --sensevoice-model-dir <dir>
                           Directory holding the SenseVoiceSmall hotword model
  --events=json            Machine-readable progress on stdout; see the events
                           section below. Off by default

asr-chunk options:
  --wav <path>             16 kHz mono wav (required)
  --start <sec>  --end <sec>
  --language <code>
  --app-root <dir>
  --data-root <dir>
  --asr <0.6b|1.7b|fluid|cohere|cohere-nano|sensevoice>
                           Recognition model (same flag, same size/variant rules
                           as transcribe)
  --clean-mode             Fluid / Cohere: enable clean speech mode
  --max-new-tokens <n>
  --out <path>             Write ASR text to file
  --backend <gpu|cpu|auto>

align options:
  --audio <path>           Media file (required)
  --text <path>            Transcript .txt / .srt / .vtt / .ass (required). One line = one
                           subtitle line; source timings are ignored
  --app-root <dir>         App root with bin/ffmpeg
  --data-root <dir>        Where models/, output/ and runs/ live
  --language <code>        zh|en|yue|ja|ko|...  (default: zh)
  --backend <gpu|cpu|auto> Inference backend (default: auto)
  --chunk-seconds <30-180> Kept for parity with transcribe; the aligner windows
                           the audio itself
  --txt                    Also write {stem}.txt (one sentence per line)
  --vtt                    Also write {stem}.vtt (WebVTT)
  --ass                    Also write {stem}.ass (karaoke)
  --lrc                    Also write {stem}.lrc (standard LRC lyrics)
  --output-json            Also write {stem}.json (subtitle JSON; default: settings.json)
  --no-srt                 Suppress the .srt file. Transcript matching needs a
                           timestamped output (SRT / VTT / ASS / LRC)
  --timeline               Also write the .timeline.json sidecar (default: off)
  --vad-refine             Drop words in silence and clamp times to speech (default: settings.json)
  --no-vad-refine          Disable VAD refinement for this run (wins if both are given)
  --script <original|simplified|traditional>
                           Chinese output script for zh / yue (default: from
                           settings.json when present, else original)
  --aligner-model-dir <dir>
                           Override this run's CTC aligner directory
  --output-dir <dir>       Directory for all enabled outputs (default: {data-root}/output)
  --save-next-to-source    Write outputs next to the source media (GUI default);
                           --output-dir is then only the fallback
  --beautify               Ignored: align never rewrites your transcript.
                           Run `transcript polish` on the text first instead
  --events=json            Machine-readable progress on stdout; see the events
                           section below. Off by default

transcript options:
  inspect --input <path> [--audio-seconds <n>] [--json]
                           Read + normalize + summarize (lines / chars / rate);
                           --json includes the text
  split   --input <path> [--lang <code>] [--preset <short|standard|loose>]
          [--audio-seconds <n>] [--json]
                           Smart-break long lines. One line = one subtitle line;
                           the source file is never written

render options:
  --timeline <path>        Measured timeline written by transcribe (required)
  --output <dir>           Where to write  (default: the timeline's own directory)
  --transcript <path>      Re-present with THIS transcript's line breaks instead of
                           the layout DP's. Reads a .txt / .srt / .vtt / .ass, ignores its timings
  --preset <id>            Segment length: short|standard|loose
                           (default: the one the timeline was measured with)
  --script <original|simplified|traditional>
                           Chinese output script, as in transcribe
  --txt                    Also write {stem}.txt (one sentence per line)
  --vtt                    Also write {stem}.vtt (WebVTT)
  --ass                    Also write {stem}.ass (karaoke)
  --lrc                    Also write {stem}.lrc (standard LRC lyrics)
  --json                   Also write {stem}.json (subtitle JSON)
  --beautify               Polish cue text (ignored when --transcript is given)
  --no-srt                 Suppress the .srt file (requires --txt, --vtt, --ass, --lrc, or --json)

download options:
  --model <id>             Model to download (required). Friendly ids:
                           0.6b | 1.7b | 0.6b-int8 | 1.7b-int8 | fluid
                             ASR; 0.6b / 1.7b take that size's fp16 checkpoint, or
                             the same size's int8 one when that is already installed;
                             fluid (or fsp) downloads Fluid Speech Pro (.nemo)
                           cohere | cohere-nano    ASR (Cohere Transcribe 2.0: nano / 2B)
                           ctc | qwen-align      aligner (CTC / ForcedAligner)
                           sensevoice            ASR / hotword rough pass (SenseVoiceSmall)
                           Exact install-layout folder names work too, e.g.
                           Qwen3-ASR-1.7B-int8, fluid-speech-pro, omniASR-CTC-300M-v2-hf
  --app-root <dir>         App root; a model already complete under its models/ counts
                           as downloaded (default: this exe's install dir)
  --data-root <dir>        Data directory; new weights land in {data-root}/models/
                           (default: --app-root)
  --model-dir <dir>        Download this model into this exact directory (wins
                           over the per-model path in settings.json)

download progress (all on one line each; wrapped here for width):
  stderr                   one human-readable line per update (bilingual)
  stdout                   one machine-readable line per update, keys always in this
                           order:
                             [download] state=<downloading|verifying|done|error>
                             model=<id> done=<bytes> total=<bytes> pct=<0-100>
                             [speed=<bytes/s>] [dir=\"<path>\"] [message=\"<reason>\"]
                           pct is omitted while total is unknown (0), speed while the
                           core reported none, dir on terminal lines only, message on
                           error lines (newlines folded to spaces, quotes to ').
                           verifying  probing what is already installed
                           done       files passed verification; an already complete
                                      model goes straight from verifying to done
                           error      exits non-zero, reason on stderr (bilingual)

events (--events=json, transcribe / align):
  stdout                   one JSON object per line; the human-readable [stage]
                           lines stay on stderr. Events, in order:
                             {\"event\":\"stage\",\"key\":\"transcribing\",\"label\":\"Transcribing\",
                              \"index\":6,\"total\":9,\"pct\":67,\"chunk\":2,\"chunkTotal\":5}
                               one per stage change, and again when the chunk pair
                               changes (transcribe, align). chunk
                               and chunkTotal are the piece in progress (2/5); both
                               are omitted when the stage has no pieces or only one.
                               index/total/pct stay the stage plan, not the chunk
                               count. key is a stable English id:
                               converting / planning / rough_transcribing /
                               loading_asr / transcribing / loading_aligner /
                               aligning / exporting. index counts from 1; total counts
                               only the stages THIS run will have (no word list -> no
                               rough_transcribing);
                               pct = index / total, rounded to an integer
                             {\"event\":\"timing\",\"key\":\"transcribing\",\"label\":\"Transcribing\",\"ms\":587}
                               per-stage wall time, emitted at the end of the run
                             {\"event\":\"total\",\"ms\":12828}
                             {\"event\":\"done\",\"output\":\"D:\\...\\x.srt\"}   success close-out
                             {\"event\":\"error\",\"message\":\"...\"}    failure; exits non-zero
                           Off by default: stdout stays empty and existing callers
                           see exactly what they saw before

Env:
  ONEASR_DATA_DIR=<dir>    Override the data directory (same as --data-root)
  ONEASR_UI_LANG=zh|en     Force UI language for CLI messages (the Electron shell
                           sets this to the app's UI language)
  ONEASR_PIPELINE_TRACE=1  Per-chunk ASR/align logs

Examples:
  oneasr-cli transcribe --input video.mp4 --app-root D:\\OneAsr --chunk-seconds 120 --backend auto
  oneasr-cli asr-chunk --wav runs\\x\\input_16k.wav --start 722 --end 843 --language zh";

const CLI_HELP_ZH: &str = "\
oneasr-cli — 免界面的 Qwen ASR + ForcedAligner 流水线

用法：
  oneasr-cli transcribe --input <音视频> [选项]
  oneasr-cli asr-chunk  --wav <16k.wav> --start <秒> --end <秒> [选项]
  oneasr-cli render     --timeline <{stem}.timeline.json> [选项]
  oneasr-cli align      --audio <音视频> --text <文稿> [选项]
  oneasr-cli transcript inspect --input <文稿> [--audio-seconds <秒>] [--json]
  oneasr-cli transcript split   --input <文稿> [--lang <代码>] [--preset <id>] [--json]
  oneasr-cli transcript polish  --input <文稿> [--audio-seconds <秒>] [--json]
  oneasr-cli download   --model <id> [--app-root <目录>] [--data-root <目录>]
  oneasr-cli status     [--app-root <目录>] [--data-root <目录>] [--json]
  oneasr-cli probe      --input <音视频> [--json]

子命令：
  transcribe   完整流水线，默认输出到 {data-root}/output/{stem}.srt（别名：run、pipeline）
  asr-chunk    只对一段时间做转写（排查幻觉 / 长度问题）
  render       重新呈现已测好的时间轴。不加载模型、不用 ffmpeg、不碰音频
  align        音视频 + 你自己的文稿 → 字幕，整个识别阶段跳过。文稿自己的分行
               就是字幕的分行（一行 = 一条），文稿那一行就是字幕那一行（逐字，
               含空格）。固定用 CTC 时间轴模型，它能整段一次生成时间轴，长音频不必切块：
               时间轴之后不再有任何改字步骤
  transcript   读 / 摘要 / 智能断句 / 美化一份文稿，不跑流水线；GUI 在打轴之前
               用它。美化只在这里做（改的是文稿本身），不会在后面再跑一遍：
               文稿模式的文字就是文稿，机器只加时间戳
  download     下载一个模型（识别 / 时间轴 / 热词）到 settings.json
               里该模型自己的目录；没有配置时落到 {data-root}/models/<目录名>。
               已装好且校验通过的不重下
  status       这份安装 + 这份设置的机器可读快照：根目录、选中的模型、就绪
               （与管线同一套 check_*_model_dir）、10 条可选模型、支持的音视频
               扩展名、能不能开跑
  probe        一个媒体文件的尺寸 + 时长 + 类型（音频/视频/其他）

status 选项：
  --app-root <目录>        应用目录（与其它子命令同一个意思；默认取本程序安装目录）
  --data-root <目录>       数据目录（放 settings.json 与 models/；默认取 --app-root）
  --json                   stdout 只输出一个 JSON 对象；人读行一律走 stderr。形状
                           （键名是契约，顺序不保证）：
                             version、app_root、data_root、models_root、output_dir、
                             backend、language、ui_language、
                             uses_native_timestamps、
                             available_languages: {ids, supports_auto}、
                             media_exts: [\"wav\", \"mp3\", ...]（全小写、不带点；
                                      与 probe 的 kind 是同一张表），
                             transcript_exts: [\"txt\", \"srt\", \"vtt\", \"ass\"]
                                      （文稿读取 / 配对用的同一张表），
                             models: {asr, aligner, sensevoice}
                                     各是 {id, dir, ready, error}，
                             catalog: [{id, roles, dir, ready}]（10 条全列；
                                      roles = [asr] | [aligner] | ...），
                             can_start: {ok, reason}
                           ready 用管线那唯一一条判据；dir 与 transcribe 解析出来的
                           完全一致；language / ui_language 都是解析后的值（不会是
                           system）。can_start.ok = false 时退出码仍是 0 —— 结论在
                           字段里，不在退出码里。media_exts 是 core 里唯一一份
                           音视频扩展名表（音频在前、视频在后，已去重）：壳拿它
                           拼文件过滤器，别再养第二份
  --language <代码>        这一行按 <代码> 识别
  --asr <0.6b|1.7b|fluid|cohere|cohere-nano|sensevoice|目录名>
                           问这个识别模型，而不是设置里选中的那个
  --aligner <ctc|qwen>     问这个时间轴模型，而不是设置里选中的那个
  --asr-model-dir <目录>   按这个目录问当前选中的识别模型
  --aligner-model-dir <目录>
                           按这个目录问当前选中的时间轴模型
  --clean-mode             按 Fluid / Cohere 精简口语（Clean）开启的状态问门禁
  --no-native-timestamps   按关闭 Fluid / Cohere 自带时间轴（需要时间轴模型）的
                           状态问门禁
  --transcript             这一行挂文稿：要求 SRT、VTT、ASS 或 LRC，并按 CTC 时间轴模型问门禁
  --hotword-group <id|组名>
                           这一行用这个热词组
  --hotwords <词表>        这一行用这份即席词表
  --txt / --vtt / --ass / --lrc / --no-srt
                           与 transcribe `同义` 的同名旗标：打开 TXT / VTT / ASS / LRC、关掉
                           SRT，其余格式不受影响（不给 --no-srt，SRT 就还开着）。
                           一个开关都不给 → 全局 settings.json 的结论；给了 → 回答
                           「这一行能不能起」，逐行门禁问的正是这个
  --output-json / --beautify
                           与 transcribe 同义：这一行开字幕 JSON / 开启美化来问门禁

probe 选项：
  --input <路径>           音视频文件（必填）
  --json                   stdout 只输出一个 JSON 对象：
                             {\"input\":\"...\",\"size_bytes\":412460,
                              \"duration_sec\":9.35,\"kind\":\"audio\"}
                           duration_sec 探不到时是 null（缺 ffmpeg、容器读不了）；
                           kind 是 audio | video | other，表在 core：两张表都不在
                           就是 other（.txt 不会再被说成音频），认得的集合就是
                           status 的 media_exts。读不到文件元数据时非 0 退出，
                           原因双语写 stderr。不带 --json：人读三行

transcribe 选项：
  --input <路径>           音视频文件（必填）
  --app-root <目录>        应用目录（含 bin/ffmpeg；默认取本程序安装目录）
  --data-root <目录>       数据目录（放 models/、output/、runs/ 与 settings.json；
                           默认取 --app-root；安装目录不可写时自动改用平台用户目录）
  --language <代码>        zh|en|yue|ja|ko|...（默认 zh）
  --chunk-seconds <30-180> VAD 分段目标时长（默认 60）
  --backend <gpu|cpu|auto> 推理后端，默认 auto（有显卡驱动走 GPU，否则 CPU）
  --asr <0.6b|1.7b|fluid|cohere|cohere-nano|sensevoice|目录名>
                           识别模型。给 Qwen 尺寸（0.6b / 1.7b）就用该尺寸的 fp16 或 int8
                           变体（fp16 优先）；给 fluid / fsp 用 Fluid Speech Pro（.nemo，
                           25 种欧洲语言，自带词级时间轴）；给完整目录名则只认它自己。不给
                           这个旗标时，以 settings.json 的选择为准；完全没有配置文件才按
                           安装布局扫描已装目录
  --asr-model-dir <目录>   这一趟改用这个识别目录（不给时用 settings.json 里
                           该模型自己的目录）
  --clean-mode             Fluid / Cohere：开启精简口语模式（去除口头禅与重复词）
  --no-native-timestamps   Fluid / Cohere：关闭自带词级时间轴，改走外挂时间轴模型
  --vad-refine             丢弃静音段误识别词并把词时间夹回语音段（默认沿用 settings.json）
  --no-vad-refine          这一趟关闭 VAD 精修（与 --vad-refine 同传时以关为准）
  --aligner <ctc|qwen>     时间轴引擎（不给时用 settings.json 的选择；没有配置才扫描，
                           默认引擎优先）
  --aligner-model-dir <目录>
                           这一趟改用这个时间轴目录
  --preset <short|standard|loose>
                           字幕长度预设（默认 standard）
  --max-new-tokens <n>     转写解码上限（仅 Qwen；默认取设置 / 2048）
  --batch <1-32>           按显卡调整一次一起转写的段数（默认 1）。加大能
                           提高显卡利用率，也更占显存。CPU 仍一段一段转
  --output <路径>          把主产物（SRT，没有则 TXT）复制到该路径
  --output-dir <目录>      所有启用格式的输出目录（默认 {data-root}/output）；
                           配合 --save-next-to-source 时只作兜底
  --save-next-to-source    输出写到源文件旁（GUI 默认）
  --txt                    额外写出 {stem}.txt（一行一句；按句末标点断句，
                           不看字幕时间轴）
  --vtt                    额外写出 {stem}.vtt（WebVTT；网页播放器与 HLS 通用）
  --ass                    额外写出 {stem}.ass（卡拉OK：逐词 / 中日韩逐字扫光）
  --lrc                    额外写出 {stem}.lrc（标准 LRC 歌词）
  --output-json            额外写出 {stem}.json（字幕 JSON；默认沿用 settings.json）
  --beautify               成稿字幕美化（标点；汉字与英文、数字之间加空格，标点旁边不加；
                           默认沿用 settings.json）
  --no-srt                 不写 .srt 文件（需配合 --txt、--vtt、--ass、--lrc 或 --output-json）
  --timeline               额外写出 .timeline.json 边车文件（默认不写，
                           --no-timeline 仍可传、同义）。只有没有任何定时产物时
                           时间轴模型才不加载（--txt --no-srt = 纯转录）
  --script <original|simplified|traditional>
                           zh / yue 的中文字形（默认 original）
  --words-json <路径>      写出 ForcedAligner 的词/字级时间轴（JSON）
  --hotword-group <id|组名>
                           使用 {data-root}/hotword.json 里保存的热词组；热词逐段
                           召回后作为提示词交给识别模型（仅对中文任务生效）
  --hotwords <词表>        直接给热词表（逗号 / 换行分隔），不经过热词组
  --sensevoice-model-dir <目录>
                           存放 SenseVoiceSmall 热词模型的目录
  --events=json            机器可读进度走 stdout，格式见下面「事件流」一节；
                           默认关闭

asr-chunk 选项：
  --wav <路径>             16 kHz 单声道 wav（必填）
  --start <秒>  --end <秒>
  --language <代码>
  --app-root <目录>
  --data-root <目录>
  --asr <0.6b|1.7b|fluid|cohere|cohere-nano|sensevoice>
                           识别模型（与 transcribe 同一个旗标，同一套尺寸/变体规则）
  --clean-mode             Fluid / Cohere：开启精简口语模式
  --max-new-tokens <n>
  --out <路径>             把转写文本写入文件
  --backend <gpu|cpu|auto>

align 选项：
  --audio <路径>           音视频文件（必填）
  --text <路径>            文稿 .txt / .srt / .vtt / .ass（必填）。一行 = 一条字幕行；
                           字幕自带的时间轴会被忽略
  --app-root <目录>        应用目录（含 bin/ffmpeg）
  --data-root <目录>       数据目录（放 models/、output/、runs/）
  --language <代码>        zh|en|yue|ja|ko|...（默认 zh）
  --backend <gpu|cpu|auto> 推理后端，默认 auto
  --chunk-seconds <30-180> 与 transcribe 保持一致；时间轴模型自己会开窗
  --txt                    额外写出 {stem}.txt（一行一句）
  --vtt                    额外写出 {stem}.vtt（WebVTT）
  --ass                    额外写出 {stem}.ass（卡拉OK）
  --lrc                    额外写出 {stem}.lrc（标准 LRC 歌词）
  --output-json            额外写出 {stem}.json（字幕 JSON；默认沿用 settings.json）
  --no-srt                 不写 .srt 文件。文稿匹配需要带时间轴的产物
                           （SRT / VTT / ASS / LRC）
  --timeline               额外写出 .timeline.json 边车文件（默认不写）
  --vad-refine             丢弃静音段误识别词并把词时间夹回语音段（默认沿用 settings.json）
  --no-vad-refine          这一趟关闭 VAD 精修（与 --vad-refine 同传时以关为准）
  --script <original|simplified|traditional>
                           zh / yue 的中文字形（有 settings.json 时默认沿用，否则 original）
  --aligner-model-dir <目录>
                           这一趟改用这个 CTC 时间轴目录
  --output-dir <目录>      所有启用格式的输出目录（默认 {data-root}/output）
  --save-next-to-source    输出写到源文件旁（GUI 默认）；--output-dir 此时只作兜底
  --beautify               会被忽略：align 从不改你文稿的字；要美化请先对文稿跑
                           transcript polish
  --events=json            机器可读进度走 stdout，格式见下面「事件流」一节；默认关闭

transcript 选项：
  inspect --input <路径> [--audio-seconds <秒>] [--json]
                           读取 + 规范化 + 摘要（行数 / 字数 / 语速）；--json 带正文
  split   --input <路径> [--lang <代码>] [--preset <short|standard|loose>]
          [--audio-seconds <秒>] [--json]
                           智能断句：只拆过长行，绝不写回原文件

render 选项：
  --timeline <路径>        transcribe 写出的已测时间轴（必填）
  --output <目录>          输出目录（默认与时间轴同目录）
  --transcript <路径>      改用这份文稿自己的分行，而不是排版 DP 的结果。
                           读 .txt / .srt / .vtt / .ass，忽略它原有的时间轴
  --preset <id>            分段时长：short|standard|loose
                           （默认沿用测量时的那个）
  --script <original|simplified|traditional>
                           中文字形，同 transcribe
  --txt                    额外写出 {stem}.txt（一行一句）
  --vtt                    额外写出 {stem}.vtt（WebVTT）
  --ass                    额外写出 {stem}.ass（卡拉OK）
  --lrc                    额外写出 {stem}.lrc（标准 LRC 歌词）
  --json                   额外写出 {stem}.json（字幕 JSON）
  --beautify               成稿字幕美化（给了 --transcript 时不生效）
  --no-srt                 不写 .srt 文件（需配合 --txt、--vtt、--ass、--lrc 或 --json）

download 选项：
  --model <id>             要下载的模型（必填）。友好写法：
                           0.6b | 1.7b | 0.6b-int8 | 1.7b-int8 | fluid
                             识别模型；0.6b / 1.7b 下该尺寸的 fp16 权重，该尺寸的
                             int8 已经装好时也认它已装（不再下一份）；fluid（或 fsp）
                             下 Fluid Speech Pro（.nemo 单文件）
                           cohere | cohere-nano    识别模型（Cohere Transcribe 2.0：nano / 2B）
                           ctc | qwen-align      时间轴模型（CTC / ForcedAligner）
                           sensevoice            识别 / 热词粗转（SenseVoiceSmall）
                           完整目录名同样可用，如 Qwen3-ASR-1.7B-int8、fluid-speech-pro、
                           omniASR-CTC-300M-v2-hf
  --app-root <目录>        应用目录；它 models/ 下已装好且校验通过的模型算「已下好」
                           （默认取本程序安装目录）
  --data-root <目录>       数据目录；新权重落在 {data-root}/models/ 下
                           （默认取 --app-root）
  --model-dir <目录>       把这个模型下载到这个确切目录（优先于 settings.json
                           里该模型自己的路径）

download 进度（每行都是一整行，这里为排版折行）：
  stderr                   每次更新一行人读文本（双语）
  stdout                   每次更新一行机器可读文本，键名与顺序固定：
                             [download] state=<downloading|verifying|done|error>
                             model=<id> done=<bytes> total=<bytes> pct=<0-100>
                             [speed=<bytes/s>] [dir=\"<路径>\"] [message=\"<原因>\"]
                           total 未知（0）时不带 pct，速度未知时不带 speed，
                           dir 只在终态出现，message 只在 error 行出现（换行折成
                           空格、引号换成单引号）。
                           verifying  正在检查已装文件
                           done       校验通过；已经装好的模型会从 verifying 直接到 done
                           error      退出码非 0，原因在 stderr（双语）

事件流（--events=json，transcribe / align）：
  stdout                   每行一个 JSON 对象；人读的 [阶段] 行仍走 stderr。事件按顺序：
                             {\"event\":\"stage\",\"key\":\"transcribing\",\"label\":\"转写\",
                              \"index\":6,\"total\":9,\"pct\":67,\"chunk\":2,\"chunkTotal\":5}
                               阶段变化时一条；同一阶段里分段变了再发一条（转写、打轴）。chunk / chunkTotal 是正在处理的第几段（2/5）；
                               这一阶段没有分段、或只有一段时不带这两个字段。
                               index / total / pct 仍是阶段计划，不是分段计数。
                               key 是稳定的英文标识：converting /
                               planning / rough_transcribing /
                               loading_asr / transcribing / loading_aligner /
                               aligning / exporting。index 从 1 数；total 只算这一趟
                               真会出现的阶段（没热词组
                               就不含 rough_transcribing）；pct = index / total 四舍五入
                             {\"event\":\"timing\",\"key\":\"transcribing\",\"label\":\"转写\",\"ms\":587}
                               每个阶段的耗时，收尾时发出
                             {\"event\":\"total\",\"ms\":12828}
                             {\"event\":\"done\",\"output\":\"D:\\...\\x.srt\"}   成功收尾
                             {\"event\":\"error\",\"message\":\"...\"}    失败收尾，退出码非 0
                           默认关闭：stdout 保持空，现有调用方看到的行为逐字不变

环境变量：
  ONEASR_DATA_DIR=<目录>   覆盖数据目录（等价于 --data-root）
  ONEASR_UI_LANG=zh|en     强制 CLI 文案语言（Electron 壳会设成界面的 UI 语言）
  ONEASR_PIPELINE_TRACE=1  打印每个分段的转写/时间轴细节

示例：
  oneasr-cli transcribe --input video.mp4 --app-root D:\\OneAsr --chunk-seconds 120 --backend auto
  oneasr-cli asr-chunk --wav runs\\x\\input_16k.wav --start 722 --end 843 --language zh
  oneasr-cli render --timeline output\\clip.timeline.json --preset short --output output";

pub fn cli_render_banner() -> &'static str {
    match ui_lang() {
        UiLang::Zh => "=== OneAsr CLI · 重渲染 ===",
        UiLang::En => "=== OneAsr CLI · render ===",
    }
}

pub const CLI_KV_TIMELINE: Str = Str::new("时间轴:  ", "timeline: ");

pub const CLI_KV_TRANSCRIPT: Str = Str::new("文稿:    ", "transcript:");

pub fn cli_align_banner() -> &'static str {
    match ui_lang() {
        UiLang::Zh => "=== OneAsr CLI · 文稿匹配 ===",
        UiLang::En => "=== OneAsr CLI · align ===",
    }
}

pub fn cli_transcript_loaded(
    lines: usize,
    units: usize,
    char_based: bool,
    ignored: bool,
) -> String {
    cli_transcript_loaded_in(ui_lang(), lines, units, char_based, ignored)
}

/// 第二段按文稿计量口径报单位总数：按字语言报字、按词语言报词（英文带单复数）。
pub fn cli_transcript_loaded_in(
    lang: UiLang,
    lines: usize,
    units: usize,
    char_based: bool,
    ignored: bool,
) -> String {
    let dropped = match (lang, ignored) {
        (UiLang::Zh, true) => "（已忽略原时间轴，将重新生成）",
        (UiLang::En, true) => " (original timings ignored; re-aligning)",
        _ => "",
    };
    match lang {
        UiLang::Zh if char_based => format!("— {lines} 行 · {units} 字{dropped}"),
        UiLang::Zh => format!("— {lines} 行 · {units} 词{dropped}"),
        UiLang::En => {
            let line_word = if lines == 1 { "line" } else { "lines" };
            let unit_word = match (char_based, units == 1) {
                (true, true) => "char",
                (true, false) => "chars",
                (false, true) => "word",
                (false, false) => "words",
            };
            format!("— {lines} {line_word} · {units} {unit_word}{dropped}")
        }
    }
}

pub fn cli_render_failed(e: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("重渲染失败: {e}"),
        UiLang::En => format!("render failed: {e}"),
    }
}

pub fn cli_render_empty(ext: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!(".{ext} 是空的，没有写出"),
        UiLang::En => format!(".{ext} came out empty; nothing written"),
    }
}

pub fn cli_timeline_read_failed(e: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("读不了时间轴: {e}"),
        UiLang::En => format!("cannot read timeline: {e}"),
    }
}

pub fn cli_preset_unknown(raw: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("未知的分段时长：{raw}（可选 short | standard | loose）"),
        UiLang::En => format!("Unknown segment length: {raw} (choose short | standard | loose)"),
    }
}

pub fn cli_script_unknown(raw: &str) -> String {
    match ui_lang() {
        UiLang::Zh => {
            format!("未知的中文字形：{raw}（可选 original | simplified | traditional）")
        }
        UiLang::En => {
            format!("Unknown Chinese script: {raw} (choose original | simplified | traditional)")
        }
    }
}

pub fn cli_transcript_encoding(name: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("文稿按 {name} 读取（不是 UTF-8；字不对就另存为 UTF-8）"),
        UiLang::En => format!(
            "transcript read as {name} (not UTF-8; re-save it as UTF-8 if the text looks wrong)"
        ),
    }
}

pub fn cli_align_needs_timed_output() -> &'static str {
    match ui_lang() {
        UiLang::Zh => "align 需要带时间轴的产物：SRT / VTT / ASS / LRC 至少启用一个",
        UiLang::En => "align needs a timestamped output: enable SRT, VTT, ASS, or LRC",
    }
}

pub fn cli_align_needs_ctc_dir(dir: &std::path::Path) -> String {
    match ui_lang() {
        UiLang::Zh => format!(
            "文稿匹配固定用 CTC 时间轴模型：{} 不是 CTC 模型目录（缺 vocab.json）。请去掉 --aligner-model-dir，或指向 omniASR-CTC-300M 那类目录。",
            dir.display()
        ),
        UiLang::En => format!(
            "align always uses the CTC aligner: {} is not a CTC model directory (no vocab.json). Drop --aligner-model-dir, or point it at an omniASR-CTC-300M style directory.",
            dir.display()
        ),
    }
}

pub fn cli_aligner_unknown(raw: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("未知的时间轴引擎：{raw}（可选 ctc | qwen，或完整目录名）"),
        UiLang::En => {
            format!("Unknown aligner engine: {raw} (choose ctc | qwen, or an exact directory name)")
        }
    }
}

pub fn cli_asr_unknown(raw: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!(
            "未知的识别模型：{raw}（可选 0.6b | 1.7b | fluid | cohere | cohere-nano | sensevoice，或完整目录名）"
        ),
        UiLang::En => {
            format!(
                "Unknown ASR model: {raw} (choose 0.6b | 1.7b | fluid | cohere | cohere-nano | sensevoice, or an exact directory name)"
            )
        }
    }
}

pub const CLI_KV_TIMESTAMPS: Str = Str::new("时间轴:  ", "timing:  ");

pub fn cli_timestamps_source(native: bool) -> &'static str {
    match (ui_lang(), native) {
        (UiLang::Zh, true) => "识别模型自带（无需时间轴模型）",
        (UiLang::Zh, false) => "外挂时间轴模型",
        (UiLang::En, true) => "built-in ASR word timestamps (aligner optional)",
        (UiLang::En, false) => "external alignment model",
    }
}

pub const CLI_HOTWORD_INLINE: Str = Str::new("命令行", "inline");

pub const CLI_ALIGN_HOTWORDS_IGNORED: Str = Str::new(
    "align 不跑识别阶段，热词对它没有作用（已忽略）",
    "align skips recognition, so hotwords have no effect here (ignored)",
);

pub const CLI_ALIGN_BEAUTIFY_IGNORED: Str = Str::new(
    "align 不改文稿的字（字幕就是你的原文），--beautify 已忽略；要美化请先对文稿跑 transcript polish",
    "align never rewrites your transcript (the subtitle IS your text), so --beautify is ignored; run `transcript polish` on the transcript instead",
);

pub fn cli_hotword_group_unknown(query: &str, options: &[(String, String)]) -> String {
    let zh = matches!(ui_lang(), UiLang::Zh);
    let list = options
        .iter()
        .map(|(id, name)| {
            if zh {
                format!("{id}（{name}）")
            } else {
                format!("{id} ({name})")
            }
        })
        .collect::<Vec<_>>()
        .join(if zh { "、" } else { ", " });
    if zh {
        format!("找不到热词组「{query}」；可用组（id 或组名都行）：{list}")
    } else {
        format!("no hotword group matches \"{query}\"; available (id or name): {list}")
    }
}

pub fn cli_hotword_group_language_mismatch(query: &str, source: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("热词组「{query}」不适用于 {source}"),
        UiLang::En => format!("hotword group \"{query}\" does not apply to {source}"),
    }
}

pub fn cli_hotword_group_ambiguous(query: &str, ids: &[&str]) -> String {
    let zh = matches!(ui_lang(), UiLang::Zh);
    let list = ids.join(if zh { "、" } else { ", " });
    if zh {
        format!("热词组「{query}」有重名，用 id 指名：{list}")
    } else {
        format!("hotword group \"{query}\" is ambiguous — use an id: {list}")
    }
}

pub fn cli_hotwords_both_flags() -> &'static str {
    match ui_lang() {
        UiLang::Zh => "--hotword-group 与 --hotwords 只能给一个",
        UiLang::En => "pass only one of --hotword-group and --hotwords",
    }
}

pub fn cli_hotwords_empty() -> &'static str {
    match ui_lang() {
        UiLang::Zh => "--hotwords 解析后没有词条（按逗号或换行分隔）",
        UiLang::En => "--hotwords contains no words after parsing (comma or newline separated)",
    }
}

pub fn cli_hotword_run(words: usize) -> String {
    match ui_lang() {
        UiLang::Zh => format!("热词:    {words} 条"),
        UiLang::En => format!("hotwords: {words} words"),
    }
}

pub fn cli_hotword_store_issue(summary: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("热词库读取异常：{summary}"),
        UiLang::En => format!("hotword store issue: {summary}"),
    }
}

pub fn cli_hotwords_language_skipped(language: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("热词已跳过：「{language}」不使用热词（只接中文）"),
        UiLang::En => {
            format!(
                "hotwords skipped: \"{language}\" does not use hotwords (Chinese and English only)"
            )
        }
    }
}

pub fn cli_unknown_command(other: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("未知命令: {other}"),
        UiLang::En => format!("unknown command: {other}"),
    }
}

pub fn cli_missing_required(name: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("缺少必需参数 {name}"),
        UiLang::En => format!("missing required {name}"),
    }
}

pub fn cli_flag_not_number(flag: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("{flag} 必须是数字（秒）"),
        UiLang::En => format!("{flag} must be a number (seconds)"),
    }
}

pub fn cli_batch_invalid() -> String {
    match ui_lang() {
        UiLang::Zh => "--batch 必须是 1 到 32 的整数".to_string(),
        UiLang::En => "--batch must be an integer from 1 to 32".to_string(),
    }
}

pub fn cli_unknown_flag(flag: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("未知参数: {flag}（不认识的 flag 不会被静默忽略）"),
        UiLang::En => format!("unknown flag: {flag} (unrecognized flags are not silently ignored)"),
    }
}

pub fn cli_backend_unknown(value: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("未知的推理后端: {value}（可选 auto | cpu | gpu）"),
        UiLang::En => format!("unknown backend: {value} (expected auto | cpu | gpu)"),
    }
}

pub fn cli_flag_not_integer(flag: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("{flag} 必须是整数"),
        UiLang::En => format!("{flag} must be an integer"),
    }
}

pub fn cli_end_before_start() -> &'static str {
    match ui_lang() {
        UiLang::Zh => "--end 必须大于 --start",
        UiLang::En => "--end must be > --start",
    }
}

pub fn cli_input_not_found(path: &std::path::Path) -> String {
    match ui_lang() {
        UiLang::Zh => format!("找不到输入文件: {}", path.display()),
        UiLang::En => format!("input not found: {}", path.display()),
    }
}

pub fn cli_wav_not_found(path: &std::path::Path) -> String {
    match ui_lang() {
        UiLang::Zh => format!("找不到 wav 文件: {}", path.display()),
        UiLang::En => format!("wav not found: {}", path.display()),
    }
}

pub fn cli_app_root_not_dir(path: &std::path::Path) -> String {
    match ui_lang() {
        UiLang::Zh => format!("--app-root 不是目录: {}", path.display()),
        UiLang::En => format!("--app-root not a directory: {}", path.display()),
    }
}

pub fn cli_data_root_not_dir(path: &std::path::Path) -> String {
    match ui_lang() {
        UiLang::Zh => format!("--data-root 已存在但不是目录: {}", path.display()),
        UiLang::En => format!(
            "--data-root exists but is not a directory: {}",
            path.display()
        ),
    }
}

pub fn cli_download_banner() -> &'static str {
    match ui_lang() {
        UiLang::Zh => "=== OneAsr CLI · 下载模型 ===",
        UiLang::En => "=== OneAsr CLI · download ===",
    }
}

pub const CLI_KV_MODEL: Str = Str::new("模型:    ", "model:   ");

pub const CLI_KV_TARGET: Str = Str::new("落点:    ", "target:  ");

pub fn cli_download_unknown(raw: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!(
            "未知的模型：{raw}（可选 0.6b | 0.6b-int8 | 1.7b | 1.7b-int8 | fluid | cohere | cohere-nano | ctc | qwen-align | sensevoice，或完整目录名）"
        ),
        UiLang::En => format!(
            "Unknown model: {raw} (choose 0.6b | 0.6b-int8 | 1.7b | 1.7b-int8 | fluid | cohere | cohere-nano | ctc | qwen-align | sensevoice, or an exact directory name)"
        ),
    }
}

pub fn cli_download_verifying(model: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("检查已装模型: {model}"),
        UiLang::En => format!("checking the installed model: {model}"),
    }
}

pub fn cli_download_already(model: &str, dir: &std::path::Path) -> String {
    match ui_lang() {
        UiLang::Zh => format!(
            "已存在且校验通过: {model} → {}（不重新下载）",
            dir.display()
        ),
        UiLang::En => format!(
            "already complete and verified: {model} → {} (not downloading again)",
            dir.display()
        ),
    }
}

pub fn cli_download_progress(model: &str, done: u64, total: u64, speed: u64) -> String {
    let mut body = model.to_string();
    if let Some(pct) = percent_of(done, total) {
        body.push_str(&format!(" {pct:.0}%"));
    }
    body.push_str(&format!(" {}", human_bytes(done)));
    if total > 0 {
        body.push_str(&format!(" / {}", human_bytes(total)));
    }
    if speed > 0 {
        let (open, close) = match ui_lang() {
            UiLang::Zh => ("（", "）"),
            UiLang::En => (" (", ")"),
        };
        body.push_str(&format!("{open}{}/s{close}", human_bytes(speed)));
    }
    match ui_lang() {
        UiLang::Zh => format!("[下载] {body}"),
        UiLang::En => format!("[download] {body}"),
    }
}

pub fn cli_download_done(model: &str, dir: &std::path::Path) -> String {
    match ui_lang() {
        UiLang::Zh => format!("下载完成: {model} → {}", dir.display()),
        UiLang::En => format!("download complete: {model} → {}", dir.display()),
    }
}

pub fn cli_download_failed(model: &str, e: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("下载失败: {model}：{e}"),
        UiLang::En => format!("download failed: {model}: {e}"),
    }
}

pub fn cli_download_dir_not_writable(dir: &std::path::Path, e: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("模型目录不可写: {}（{e}）", dir.display()),
        UiLang::En => format!("model directory is not writable: {} ({e})", dir.display()),
    }
}

pub fn cli_download_cancelled(model: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("下载已取消: {model}"),
        UiLang::En => format!("download cancelled: {model}"),
    }
}

pub fn cli_download_event(
    state: &str,
    model: &str,
    done: u64,
    total: u64,
    speed: u64,
    dir: Option<&std::path::Path>,
    message: Option<&str>,
) -> String {
    let mut line = format!("[download] state={state} model={model} done={done} total={total}");
    if let Some(pct) = percent_of(done, total) {
        line.push_str(&format!(" pct={pct:.0}"));
    }
    if speed > 0 {
        line.push_str(&format!(" speed={speed}"));
    }
    if let Some(dir) = dir {
        line.push_str(&format!(" dir=\"{}\"", dir.display()));
    }
    if let Some(message) = message {
        let one_line: String = message
            .replace(['\r', '\n'], " ")
            .replace('"', "'")
            .chars()
            .take(300)
            .collect();
        line.push_str(&format!(" message=\"{one_line}\""));
    }
    line
}

fn percent_of(done: u64, total: u64) -> Option<f32> {
    (total > 0).then(|| ((done as f64 / total as f64) * 100.0).clamp(0.0, 100.0) as f32)
}

fn human_bytes(n: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let x = n as f64;
    if x >= GB {
        format!("{:.2} GB", x / GB)
    } else if x >= MB {
        format!("{:.1} MB", x / MB)
    } else if x >= KB {
        format!("{:.0} KB", x / KB)
    } else {
        format!("{n} B")
    }
}

pub fn cli_status_banner() -> &'static str {
    match ui_lang() {
        UiLang::Zh => "=== OneAsr CLI · 状态 ===",
        UiLang::En => "=== OneAsr CLI · status ===",
    }
}

pub const CLI_KV_VERSION: Str = Str::new("版本:    ", "version: ");

pub const CLI_KV_MODELS_ROOT: Str = Str::new("模型库:  ", "models:  ");

pub const CLI_KV_BACKEND: Str = Str::new("后端:    ", "backend: ");

pub const CLI_KV_LANGUAGE: Str = Str::new("语言:    ", "language:");

pub const CLI_KV_UI_LANGUAGE: Str = Str::new("界面语言:", "ui:      ");

pub const CLI_KV_MEDIA_EXTS: Str = Str::new("媒体扩展:", "media:   ");

pub const CLI_KV_CAN_START: Str = Str::new("开跑:    ", "can_start:");

pub fn cli_status_models_header() -> &'static str {
    match ui_lang() {
        UiLang::Zh => "[模型]",
        UiLang::En => "[models]",
    }
}

pub fn cli_status_catalog_header() -> &'static str {
    match ui_lang() {
        UiLang::Zh => "[可选模型]",
        UiLang::En => "[catalog]",
    }
}

fn ready_tag(ready: bool) -> &'static str {
    match (ready, ui_lang()) {
        (true, UiLang::Zh) => "就绪  ",
        (true, UiLang::En) => "ready ",
        (false, UiLang::Zh) => "未就绪",
        (false, UiLang::En) => "not ready",
    }
}

pub fn cli_model_row(
    role: &str,
    id: &str,
    dir: &std::path::Path,
    ready: bool,
    error: Option<&str>,
) -> String {
    match (ready, error) {
        (false, Some(e)) => format!("{role:<10} {} {id}  {e}", ready_tag(false)),
        _ => format!("{role:<10} {} {id}  {}", ready_tag(ready), dir.display()),
    }
}

pub fn cli_catalog_row(kind: &str, id: &str, ready: bool) -> String {
    format!("{kind:<10} {} {id}", ready_tag(ready))
}

pub fn cli_can_start_line(ok: bool, reason: Option<&str>) -> String {
    match (ui_lang(), ok, reason) {
        (UiLang::Zh, true, _) => "可以开跑".to_string(),
        (UiLang::Zh, false, Some(r)) => format!("开不了跑：{r}"),
        (UiLang::Zh, false, None) => "开不了跑".to_string(),
        (UiLang::En, true, _) => "ready to start".to_string(),
        (UiLang::En, false, Some(r)) => format!("cannot start: {r}"),
        (UiLang::En, false, None) => "cannot start".to_string(),
    }
}

pub const CLI_KV_SIZE: Str = Str::new("大小:    ", "size:    ");

pub const CLI_KV_DURATION: Str = Str::new("时长:    ", "duration:");

pub const CLI_KV_KIND: Str = Str::new("类型:    ", "kind:    ");

pub fn cli_probe_duration(secs: Option<f64>) -> String {
    match (secs, ui_lang()) {
        (Some(s), _) => format!("{s:.2} s"),
        (None, UiLang::Zh) => "未知".to_string(),
        (None, UiLang::En) => "unknown".to_string(),
    }
}

pub fn cli_probe_failed(path: &std::path::Path, e: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("读不到文件信息: {}（{e}）", path.display()),
        UiLang::En => format!("cannot read file metadata: {} ({e})", path.display()),
    }
}

pub fn cli_events_unknown(raw: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("--events 只支持 json，收到: {raw}"),
        UiLang::En => format!("--events only supports json, got: {raw}"),
    }
}

pub fn cli_transcribe_banner() -> &'static str {
    match ui_lang() {
        UiLang::Zh => "=== OneAsr CLI · 转写 ===",
        UiLang::En => "=== OneAsr CLI · transcribe ===",
    }
}

pub const CLI_KV_INPUT: Str = Str::new("输入:    ", "input:   ");

pub const CLI_KV_APP: Str = Str::new("应用:    ", "app:     ");

pub const CLI_KV_DATA: Str = Str::new("数据:    ", "data:    ");

pub const CLI_KV_ASR: Str = Str::new("ASR 模型:", "asr:     ");

pub const CLI_KV_ALIGN: Str = Str::new("时间轴模型:", "align:   ");

pub const CLI_KV_OUTPUT: Str = Str::new("输出:    ", "output:  ");

pub fn cli_kv(label: Str, path: &std::path::Path) -> String {
    cli_kv_str(label, &path.display().to_string())
}

pub fn cli_kv_str(label: Str, value: &str) -> String {
    format!("{}{}", t(label), value)
}

pub fn cli_run_flags_decode(
    lang: &str,
    chunk: u32,
    backend: &str,
    max_new_tokens: usize,
    batch: usize,
) -> String {
    format!(
        "lang={lang} chunk={chunk}s backend={backend} max_new_tokens={max_new_tokens} batch={batch}"
    )
}

pub fn cli_run_flags_output(srt: bool, txt: bool, script: &str) -> String {
    format!("srt={srt} txt={txt} script={script}")
}

pub fn cli_stage(label: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("[阶段] {label}"),
        UiLang::En => format!("[stage] {label}"),
    }
}

pub fn cli_warn(msg: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("[警告] {msg}"),
        UiLang::En => format!("[warn] {msg}"),
    }
}

pub fn cli_ok_output(path: &std::path::Path) -> String {
    match ui_lang() {
        UiLang::Zh => format!("完成 output={}", path.display()),
        UiLang::En => format!("OK output={}", path.display()),
    }
}

pub fn cli_copy_failed(e: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("复制输出失败: {e}"),
        UiLang::En => format!("copy output failed: {e}"),
    }
}

pub fn cli_copied(path: &std::path::Path) -> String {
    match ui_lang() {
        UiLang::Zh => format!("已复制 → {}", path.display()),
        UiLang::En => format!("copied → {}", path.display()),
    }
}

pub fn cli_words_written(path: &std::path::Path) -> String {
    match ui_lang() {
        UiLang::Zh => format!("词级时间轴 → {}", path.display()),
        UiLang::En => format!("words → {}", path.display()),
    }
}

pub fn cli_timing(wall_secs: f64, total_ms: u64, stages: usize) -> String {
    format!("wall={wall_secs:.1}s total_ms={total_ms} stages={stages}")
}

pub fn cli_stage_row(label: &str, dur: &str) -> String {
    format!("  {label:<12} {dur:>8}")
}

pub fn cli_failed(wall_secs: f64, e: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("失败（耗时 {wall_secs:.1}s）: {e}"),
        UiLang::En => format!("FAIL after {wall_secs:.1}s: {e}"),
    }
}

pub fn cli_slice_done(start: f32, end: f32, len_secs: f32, path: &std::path::Path) -> String {
    match ui_lang() {
        UiLang::Zh => format!(
            "切片 {start:.3}-{end:.3}（{len_secs:.1}s）→ {}",
            path.display()
        ),
        UiLang::En => format!(
            "slice {start:.3}-{end:.3} ({len_secs:.1}s) → {}",
            path.display()
        ),
    }
}

pub fn cli_slice_failed(e: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("切片失败: {e}"),
        UiLang::En => format!("slice_wav: {e}"),
    }
}

pub fn cli_transcribe_failed(e: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("转写失败: {e}"),
        UiLang::En => format!("transcription failed: {e}"),
    }
}

pub fn cli_chars(chars: usize, raw_chars: usize, elapsed_secs: f64) -> String {
    format!("chars={chars} raw_chars={raw_chars} elapsed={elapsed_secs:.1}s")
}

pub const CLI_ASR_TEXT_BEGIN: Str = Str::new("--- 识别文本开始 ---", "--- ASR TEXT BEGIN ---");

pub const CLI_ASR_TEXT_END: Str = Str::new("--- 识别文本结束 ---", "--- ASR TEXT END ---");

pub fn cli_write_failed(e: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("写入失败: {e}"),
        UiLang::En => format!("write: {e}"),
    }
}

pub fn cli_wrote(path: &std::path::Path) -> String {
    match ui_lang() {
        UiLang::Zh => format!("已写入 {}", path.display()),
        UiLang::En => format!("wrote {}", path.display()),
    }
}

pub fn cli_ffmpeg_fallback(bin: &std::path::Path, source: &str) -> String {
    match ui_lang() {
        UiLang::Zh => format!("ffmpeg: {} 下没有 ffmpeg，改用 {source}", bin.display()),
        UiLang::En => format!("ffmpeg: no binary under {} — using {source}", bin.display()),
    }
}

pub fn cli_ffmpeg_not_found(bin: &std::path::Path) -> String {
    match ui_lang() {
        UiLang::Zh => format!(
            "找不到 ffmpeg：把二进制放进 {}，或把 ffmpeg 加进 PATH",
            bin.display()
        ),
        UiLang::En => format!(
            "ffmpeg not found: put a binary in {} or install ffmpeg on PATH",
            bin.display()
        ),
    }
}

#[cfg(windows)]
fn system_lang_code() -> Option<String> {
    unsafe extern "system" {
        fn GetUserDefaultUILanguage() -> u16;
    }

    let langid = unsafe { GetUserDefaultUILanguage() };
    Some(match langid & 0x3ff {
        0x0004 => "zh".to_string(),
        _ => "en".to_string(),
    })
}

#[cfg(not(windows))]
fn system_lang_code() -> Option<String> {
    std::env::var("LC_ALL")
        .or_else(|_| std::env::var("LC_MESSAGES"))
        .or_else(|_| std::env::var("LANG"))
        .ok()
}

#[cfg(test)]
pub fn with_ui_lang<R>(lang: UiLang, f: impl FnOnce() -> R) -> R {
    struct Restore(Option<UiLang>);
    impl Drop for Restore {
        fn drop(&mut self) {
            SCOPED_UI_LANG.set(self.0);
        }
    }
    let _restore = Restore(SCOPED_UI_LANG.replace(Some(lang)));
    f()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_transcript_loaded_names_the_measured_unit() {
        assert_eq!(
            cli_transcript_loaded_in(UiLang::Zh, 3, 24, false, false),
            "— 3 行 · 24 词"
        );
        assert_eq!(
            cli_transcript_loaded_in(UiLang::Zh, 3, 57, true, false),
            "— 3 行 · 57 字"
        );
        assert_eq!(
            cli_transcript_loaded_in(UiLang::En, 3, 24, false, false),
            "— 3 lines · 24 words"
        );
        assert_eq!(
            cli_transcript_loaded_in(UiLang::En, 1, 1, false, false),
            "— 1 line · 1 word"
        );
        assert_eq!(
            cli_transcript_loaded_in(UiLang::En, 1, 9, true, false),
            "— 1 line · 9 chars"
        );
        assert_eq!(
            cli_transcript_loaded_in(UiLang::En, 2, 1, true, false),
            "— 2 lines · 1 char"
        );
        assert_eq!(
            cli_transcript_loaded_in(UiLang::En, 1, 1, true, true),
            "— 1 line · 1 char (original timings ignored; re-aligning)"
        );
        assert_eq!(
            cli_transcript_loaded_in(UiLang::Zh, 1, 1, false, true),
            "— 1 行 · 1 词（已忽略原时间轴，将重新生成）"
        );
    }

    #[test]
    fn from_code_maps_zh_and_rest_to_en() {
        assert_eq!(UiLang::from_code("zh"), UiLang::Zh);
        assert_eq!(UiLang::from_code("zh-CN"), UiLang::Zh);
        assert_eq!(UiLang::from_code("zh_TW"), UiLang::Zh);
        assert_eq!(UiLang::from_code("en-US"), UiLang::En);
        assert_eq!(UiLang::from_code("ja"), UiLang::En);
        assert_eq!(UiLang::from_code("C"), UiLang::En);
        assert_eq!(UiLang::from_code(""), UiLang::En);
    }

    #[test]
    fn setting_value_round_trips() {
        assert_eq!(UiLang::Zh.setting_value(), "zh");
        assert_eq!(UiLang::En.setting_value(), "en");
    }

    #[test]
    fn scoped_ui_lang_is_isolated_from_other_threads() {
        enable_scoped_ui_lang();
        set_ui_lang(UiLang::Zh);
        std::thread::spawn(|| {
            enable_scoped_ui_lang();
            set_ui_lang(UiLang::En);
            assert_eq!(ui_lang(), UiLang::En);
        })
        .join()
        .unwrap();
        assert_eq!(ui_lang(), UiLang::Zh, "另一用例切换英文不应影响本线程");
    }

    #[test]
    fn normalize_ui_language_whitelists() {
        assert_eq!(normalize_ui_language("system"), "system");
        assert_eq!(normalize_ui_language("zh"), "zh");
        assert_eq!(normalize_ui_language(" ZH "), "zh");
        assert_eq!(normalize_ui_language("zh-CN"), "zh");
        assert_eq!(normalize_ui_language("zh-Hans"), "zh");
        assert_eq!(normalize_ui_language("en"), "en");
        assert_eq!(normalize_ui_language("fr"), "system");
        assert_eq!(normalize_ui_language(""), "system");
        assert_eq!(normalize_ui_language("garbage"), "system");
    }

    #[test]
    fn t_returns_pair_by_lang() {
        let s = Str::new("设置", "Settings");
        with_ui_lang(UiLang::Zh, || assert_eq!(t(s), "设置"));
        with_ui_lang(UiLang::En, || assert_eq!(t(s), "Settings"));
    }

    #[test]
    fn str_get_reads_the_explicit_language_without_the_global() {
        let s = Str::new("设置", "Settings");
        assert_eq!(s.get(UiLang::Zh), "设置");
        assert_eq!(s.get(UiLang::En), "Settings");
    }

    #[test]
    fn cli_help_documents_batch() {
        let zh = with_ui_lang(UiLang::Zh, cli_help);
        let en = with_ui_lang(UiLang::En, cli_help);
        assert!(
            zh.contains("--batch <1-32>") && zh.contains("显卡利用率"),
            "{zh}"
        );
        assert!(
            en.contains("--batch <1-32>") && en.contains("GPU utilization"),
            "{en}"
        );
        with_ui_lang(UiLang::Zh, || {
            assert_eq!(cli_batch_invalid(), "--batch 必须是 1 到 32 的整数");
        });
        with_ui_lang(UiLang::En, || {
            assert_eq!(
                cli_batch_invalid(),
                "--batch must be an integer from 1 to 32"
            );
        });
        with_ui_lang(UiLang::Zh, || {
            assert!(cli_unknown_flag("--jsonn").contains("--jsonn"));
            assert!(cli_backend_unknown("bogus").contains("bogus"));
            assert_eq!(
                cli_flag_not_integer("--chunk-seconds"),
                "--chunk-seconds 必须是整数"
            );
        });
        with_ui_lang(UiLang::En, || {
            assert!(cli_unknown_flag("--jsonn").contains("unknown flag"));
            assert!(cli_backend_unknown("bogus").contains("auto | cpu | gpu"));
            assert_eq!(
                cli_flag_not_integer("--chunk-seconds"),
                "--chunk-seconds must be an integer"
            );
        });
    }

    #[test]
    fn cli_help_is_bilingual() {
        let zh = with_ui_lang(UiLang::Zh, cli_help);
        let en = with_ui_lang(UiLang::En, cli_help);
        assert!(zh.contains("用法："), "zh help must be Chinese: {zh}");
        assert!(
            zh.contains("转写"),
            "zh help must use the glossary term 转写"
        );
        assert!(
            en.contains("Usage:"),
            "en help keeps the upstream wording: {en}"
        );
        assert!(en.contains("transcribe"));
        assert_ne!(zh, en);
    }

    #[test]
    fn cli_help_states_the_txt_and_no_timeline_contract() {
        fn section<'a>(help: &'a str, header: &str) -> &'a str {
            let start = help
                .find(header)
                .unwrap_or_else(|| panic!("help has no {header} section"));
            let rest = &help[start..];
            let end = rest.find("\n\n").unwrap_or(rest.len());
            &rest[..end]
        }

        let zh = with_ui_lang(UiLang::Zh, cli_help);
        let en = with_ui_lang(UiLang::En, cli_help);

        let zh_render = section(zh, "render 选项：");
        assert!(
            zh_render.contains("--txt") && zh_render.contains("额外写出 {stem}.txt（一行一句）"),
            "render options must say one sentence per line: {zh_render}"
        );
        let en_render = section(en, "render options:");
        assert!(
            en_render.contains("--txt")
                && en_render.contains("Also write {stem}.txt (one sentence per line)"),
            "render options must say one sentence per line: {en_render}"
        );

        assert!(
            zh.contains("只有没有任何定时产物时"),
            "zh help must scope the aligner skip: {zh}"
        );
        assert!(
            en.contains("With no timed output"),
            "en help must scope the aligner skip: {en}"
        );
        assert!(
            !en.contains("Nothing consumes the"),
            "the old overstated wording must be gone: {en}"
        );
    }

    #[test]
    fn cli_messages_follow_the_ui_language() {
        let path = std::path::Path::new("C:/tmp/video.mp4");
        with_ui_lang(UiLang::Zh, || {
            assert_eq!(cli_unknown_command("foo"), "未知命令: foo");
            assert_eq!(cli_flag_not_number("--start"), "--start 必须是数字（秒）");
            assert_eq!(cli_missing_required("--input"), "缺少必需参数 --input");
            assert_eq!(
                cli_input_not_found(path),
                "找不到输入文件: C:/tmp/video.mp4"
            );
            assert_eq!(cli_stage("转写"), "[阶段] 转写");
            assert_eq!(cli_kv(CLI_KV_INPUT, path), "输入:    C:/tmp/video.mp4");
            assert_eq!(t(CLI_ASR_TEXT_BEGIN), "--- 识别文本开始 ---");
        });
        with_ui_lang(UiLang::En, || {
            assert_eq!(cli_unknown_command("foo"), "unknown command: foo");
            assert_eq!(
                cli_flag_not_number("--start"),
                "--start must be a number (seconds)"
            );
            assert_eq!(cli_missing_required("--input"), "missing required --input");
            assert_eq!(
                cli_input_not_found(path),
                "input not found: C:/tmp/video.mp4"
            );
            assert_eq!(cli_stage("Transcribing"), "[stage] Transcribing");
            assert_eq!(cli_kv(CLI_KV_INPUT, path), "input:   C:/tmp/video.mp4");
            assert_eq!(t(CLI_ASR_TEXT_END), "--- ASR TEXT END ---");
        });
    }

    #[test]
    fn cli_help_documents_the_hotword_flags() {
        let zh = with_ui_lang(UiLang::Zh, cli_help);
        let en = with_ui_lang(UiLang::En, cli_help);
        for flag in ["--hotword-group", "--hotwords", "--sensevoice-model-dir"] {
            assert!(zh.contains(flag), "zh help 少了 {flag}: {zh}");
            assert!(en.contains(flag), "en help 少了 {flag}: {en}");
        }
        assert!(
            zh.contains("仅对中文"),
            "zh help 要写明热词的语言范围: {zh}"
        );
        assert!(
            en.contains("Chinese / English"),
            "en help 要写明热词的语言范围: {en}"
        );
    }

    #[test]
    fn cli_hotword_messages_follow_the_ui_language() {
        let options = vec![
            ("default".to_string(), "默认".to_string()),
            ("terms".to_string(), "术语表".to_string()),
        ];
        with_ui_lang(UiLang::Zh, || {
            assert_eq!(
                cli_hotword_group_unknown("nope", &options),
                "找不到热词组「nope」；可用组（id 或组名都行）：default（默认）、terms（术语表）"
            );
            assert_eq!(
                cli_hotword_group_ambiguous("甲", &["g1", "g2"]),
                "热词组「甲」有重名，用 id 指名：g1、g2"
            );
            assert_eq!(
                cli_hotwords_both_flags(),
                "--hotword-group 与 --hotwords 只能给一个"
            );
            assert_eq!(
                cli_hotwords_empty(),
                "--hotwords 解析后没有词条（按逗号或换行分隔）"
            );
            assert_eq!(cli_hotword_run(64), "热词:    64 条");
            assert_eq!(
                cli_hotword_store_issue("parse error: bad json"),
                "热词库读取异常：parse error: bad json"
            );
            assert_eq!(
                cli_hotwords_language_skipped("ja"),
                "热词已跳过：「ja」不使用热词（只接中文）"
            );
        });
        with_ui_lang(UiLang::En, || {
            assert_eq!(
                cli_hotword_group_unknown("nope", &options),
                "no hotword group matches \"nope\"; available (id or name): default (默认), terms (术语表)"
            );
            assert_eq!(
                cli_hotword_group_ambiguous("甲", &["g1", "g2"]),
                "hotword group \"甲\" is ambiguous — use an id: g1, g2"
            );
            assert_eq!(
                cli_hotwords_both_flags(),
                "pass only one of --hotword-group and --hotwords"
            );
            assert_eq!(
                cli_hotwords_empty(),
                "--hotwords contains no words after parsing (comma or newline separated)"
            );
            assert_eq!(cli_hotword_run(64), "hotwords: 64 words");
            assert_eq!(
                cli_hotword_store_issue("parse error: bad json"),
                "hotword store issue: parse error: bad json"
            );
            assert_eq!(
                cli_hotwords_language_skipped("ja"),
                "hotwords skipped: \"ja\" does not use hotwords (Chinese and English only)"
            );
        });
    }

    #[test]
    fn cli_help_documents_the_download_command_and_its_progress_contract() {
        let zh = with_ui_lang(UiLang::Zh, cli_help);
        let en = with_ui_lang(UiLang::En, cli_help);
        for (lang, help) in [("zh", zh), ("en", en)] {
            assert!(
                help.contains("download"),
                "{lang} help 少了 download 子命令"
            );
            assert!(help.contains("--model"), "{lang} help 少了 --model");

            assert!(
                help.contains("state=<downloading|verifying|done|error>"),
                "{lang} help 没写状态取值: {help}"
            );
            assert!(
                help.contains("model=<id> done=<bytes> total=<bytes> pct=<0-100>"),
                "{lang} help 没写机器行格式"
            );

            for id in [
                "0.6b",
                "0.6b-int8",
                "1.7b",
                "1.7b-int8",
                "fluid",
                "cohere",
                "cohere-nano",
                "ctc",
                "qwen-align",
                "sensevoice",
            ] {
                assert!(help.contains(id), "{lang} help 少了 id {id}");
            }
            for flag in ["--clean-mode", "--no-native-timestamps"] {
                assert!(help.contains(flag), "{lang} help 少了 {flag}");
            }
            assert!(
                !help.contains("7 条") && !help.contains("all 7"),
                "{lang} help 仍残留旧的 7 条模型数量：{help}"
            );
        }
    }

    #[test]
    fn cli_download_messages_follow_the_ui_language() {
        let dir = std::path::Path::new("models").join("Qwen3-ASR-0.6B-hf");
        with_ui_lang(UiLang::Zh, || {
            assert_eq!(t(CLI_KV_MODEL), "模型:    ");
            assert_eq!(t(CLI_KV_TARGET), "落点:    ");
            assert_eq!(
                cli_download_unknown("nope"),
                "未知的模型：nope（可选 0.6b | 0.6b-int8 | 1.7b | 1.7b-int8 | fluid | cohere | cohere-nano | ctc | qwen-align | sensevoice，或完整目录名）"
            );
            assert_eq!(
                cli_download_progress("Qwen3-ASR-0.6B-hf", 1_073_741_824, 2_147_483_648, 8_388_608),
                "[下载] Qwen3-ASR-0.6B-hf 50% 1.00 GB / 2.00 GB（8.0 MB/s）"
            );

            assert_eq!(
                cli_download_progress("sensevoice", 5, 0, 0),
                "[下载] sensevoice 5 B"
            );
            assert_eq!(
                cli_download_already("Qwen3-ASR-0.6B-hf", &dir),
                format!(
                    "已存在且校验通过: Qwen3-ASR-0.6B-hf → {}（不重新下载）",
                    dir.display()
                )
            );
        });
        with_ui_lang(UiLang::En, || {
            assert_eq!(t(CLI_KV_MODEL), "model:   ");
            assert_eq!(
                cli_download_progress("Qwen3-ASR-0.6B-hf", 1_073_741_824, 2_147_483_648, 8_388_608),
                "[download] Qwen3-ASR-0.6B-hf 50% 1.00 GB / 2.00 GB (8.0 MB/s)"
            );
            assert_eq!(
                cli_download_failed("sensevoice", "os error 5"),
                "download failed: sensevoice: os error 5"
            );
        });
    }

    #[test]
    fn cli_download_event_stays_language_neutral() {
        let dir = std::path::Path::new("some dir");
        for lang in [UiLang::Zh, UiLang::En] {
            with_ui_lang(lang, || {
                assert_eq!(
                    cli_download_event(
                        "downloading",
                        "Qwen3-ASR-0.6B-hf",
                        1_073_741_824,
                        2_147_483_648,
                        8_388_608,
                        None,
                        None
                    ),
                    "[download] state=downloading model=Qwen3-ASR-0.6B-hf done=1073741824 total=2147483648 pct=50 speed=8388608"
                );

                assert_eq!(
                    cli_download_event("verifying", "sensevoice", 0, 0, 0, None, None),
                    "[download] state=verifying model=sensevoice done=0 total=0"
                );

                assert_eq!(
                    cli_download_event("done", "sensevoice", 100, 100, 0, Some(dir), None),
                    format!(
                        "[download] state=done model=sensevoice done=100 total=100 pct=100 dir=\"{}\"",
                        dir.display()
                    )
                );

                assert_eq!(
                    cli_download_event(
                        "error",
                        "sensevoice",
                        100,
                        200,
                        0,
                        None,
                        Some("connection reset\nretry")
                    ),
                    "[download] state=error model=sensevoice done=100 total=200 pct=50 message=\"connection reset retry\""
                );
            });
        }
    }

    #[test]
    fn cli_machine_readable_lines_stay_language_neutral() {
        for lang in [UiLang::Zh, UiLang::En] {
            with_ui_lang(lang, || {
                assert_eq!(
                    cli_run_flags_decode("zh", 60, "auto", 2048, 1),
                    "lang=zh chunk=60s backend=auto max_new_tokens=2048 batch=1"
                );
                assert_eq!(
                    cli_run_flags_output(true, false, "原文"),
                    "srt=true txt=false script=原文"
                );
                assert_eq!(
                    cli_timing(12.3, 12_300, 3),
                    "wall=12.3s total_ms=12300 stages=3"
                );
                assert_eq!(cli_chars(5, 7, 2.0), "chars=5 raw_chars=7 elapsed=2.0s");
                let row = cli_stage_row("asr", "12.3s");
                assert!(row.starts_with("  asr"), "{row}");
                assert!(row.ends_with("12.3s"), "{row}");
                assert_eq!(row.chars().count(), 2 + 12 + 1 + 8, "{row}");
            });
        }
    }

    #[test]
    fn cli_status_and_probe_helpers_follow_the_ui_language() {
        let path = std::path::Path::new("C:/tmp/x");
        with_ui_lang(UiLang::Zh, || {
            assert_eq!(cli_status_banner(), "=== OneAsr CLI · 状态 ===");
            assert_eq!(cli_kv(CLI_KV_VERSION, path), "版本:    C:/tmp/x");
            assert_eq!(cli_can_start_line(true, None), "可以开跑");
            assert_eq!(
                cli_can_start_line(false, Some("缺模型")),
                "开不了跑：缺模型"
            );
            let not_ready = cli_model_row("asr", "m", path, false, Some("缺文件"));
            assert!(
                not_ready.starts_with("asr")
                    && not_ready.contains("未就绪")
                    && not_ready.ends_with("缺文件"),
                "{not_ready}"
            );
            let ready = cli_model_row("asr", "m", path, true, None);
            assert!(
                ready.contains("就绪") && ready.contains("C:/tmp/x"),
                "{ready}"
            );
            assert!(cli_catalog_row("asr", "m", true).contains("就绪"));
            assert_eq!(cli_probe_duration(None), "未知");
            assert_eq!(cli_probe_duration(Some(9.35)), "9.35 s");
            assert_eq!(
                cli_kv_str(CLI_KV_MEDIA_EXTS, "wav, mp4"),
                "媒体扩展:wav, mp4"
            );
            assert_eq!(
                cli_probe_failed(path, "os error 2"),
                "读不到文件信息: C:/tmp/x（os error 2）"
            );
            assert_eq!(cli_events_unknown("xml"), "--events 只支持 json，收到: xml");
        });
        with_ui_lang(UiLang::En, || {
            assert_eq!(cli_status_banner(), "=== OneAsr CLI · status ===");
            assert_eq!(cli_kv(CLI_KV_VERSION, path), "version: C:/tmp/x");
            assert_eq!(cli_can_start_line(true, None), "ready to start");
            assert_eq!(
                cli_can_start_line(false, Some("missing")),
                "cannot start: missing"
            );
            let row = cli_model_row("asr", "m", path, true, None);
            assert!(row.contains("ready") && row.contains("C:/tmp/x"), "{row}");
            assert_eq!(cli_probe_duration(None), "unknown");
            assert_eq!(
                cli_kv_str(CLI_KV_MEDIA_EXTS, "wav, mp4"),
                "media:   wav, mp4"
            );
            assert_eq!(
                cli_events_unknown("xml"),
                "--events only supports json, got: xml"
            );
        });
    }

    #[test]
    fn cli_str_table_has_no_single_sided_entries() {
        let table = [
            ("CLI_KV_INPUT", CLI_KV_INPUT),
            ("CLI_KV_APP", CLI_KV_APP),
            ("CLI_KV_DATA", CLI_KV_DATA),
            ("CLI_KV_ASR", CLI_KV_ASR),
            ("CLI_KV_ALIGN", CLI_KV_ALIGN),
            ("CLI_KV_OUTPUT", CLI_KV_OUTPUT),
            ("CLI_KV_MODEL", CLI_KV_MODEL),
            ("CLI_KV_TARGET", CLI_KV_TARGET),
            ("CLI_KV_TIMELINE", CLI_KV_TIMELINE),
            ("CLI_KV_VERSION", CLI_KV_VERSION),
            ("CLI_KV_MODELS_ROOT", CLI_KV_MODELS_ROOT),
            ("CLI_KV_BACKEND", CLI_KV_BACKEND),
            ("CLI_KV_LANGUAGE", CLI_KV_LANGUAGE),
            ("CLI_KV_UI_LANGUAGE", CLI_KV_UI_LANGUAGE),
            ("CLI_KV_MEDIA_EXTS", CLI_KV_MEDIA_EXTS),
            ("CLI_KV_CAN_START", CLI_KV_CAN_START),
            ("CLI_KV_SIZE", CLI_KV_SIZE),
            ("CLI_KV_DURATION", CLI_KV_DURATION),
            ("CLI_KV_KIND", CLI_KV_KIND),
            ("CLI_ASR_TEXT_BEGIN", CLI_ASR_TEXT_BEGIN),
            ("CLI_ASR_TEXT_END", CLI_ASR_TEXT_END),
            ("CLI_HOTWORD_INLINE", CLI_HOTWORD_INLINE),
            ("CLI_ALIGN_HOTWORDS_IGNORED", CLI_ALIGN_HOTWORDS_IGNORED),
            ("CLI_ALIGN_BEAUTIFY_IGNORED", CLI_ALIGN_BEAUTIFY_IGNORED),
        ];
        for (name, s) in table {
            assert!(!s.zh.trim().is_empty(), "{name}: zh 侧为空");
            assert!(!s.en.trim().is_empty(), "{name}: en 侧为空");
        }
    }
}

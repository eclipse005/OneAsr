//! 转写运行器：把一条任务交给 `oneasr-cli transcribe --events=json` 跑，并把
//! 它的 stdout 事件翻译成界面能用的进度。
//!
//! 为什么走 CLI 而不是在 UI 进程里直接调 core：CLI 的协议（参数、事件、退出码）
//! 是仓库里已经用测试钉住的契约（`oneasr-cli.rs`），一次崩溃只死一个子进程；
//! 界面这边的代码因此只有"拼参数 + 解析事件"两件事。

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::Sender;

use oneasr_core::settings::Settings;

use crate::app::Msg;
use crate::app::task::Task;

/// CLI 可执行文件的位置：`bin/`（打包后）→ `target/debug` → `target/release`（开发）。
pub fn cli_path(app_root: &Path) -> Option<PathBuf> {
    let name = if cfg!(windows) {
        "oneasr-cli.exe"
    } else {
        "oneasr-cli"
    };
    [
        // 打包后：bin/ 下；开发运行：和界面 exe 同目录（target/debug）。
        app_root.join("bin").join(name),
        app_root.join(name),
        app_root.join("target").join("debug").join(name),
        app_root.join("target").join("release").join(name),
    ]
    .into_iter()
    .find(|p| p.is_file())
}

/// 按设置与这一行的参数拼出 CLI 参数表（纯函数，单测直接断言）。
pub fn build_args(settings: &Settings, task: &Task, app_root: &Path) -> Vec<String> {
    // 挂了文稿 = 走 `align`：文字来自用户，不再识别；`--text` 是脚本的唯一入口。
    // 没有文稿才走 `transcribe`。两条子命令的输出旗标同义（见 CLI 的 cmd_align）。
    let script = task.transcript.as_ref().and_then(|s| s.path.as_deref());
    let mut args: Vec<String> = if let Some(script) = script {
        vec![
            "align".into(),
            "--audio".into(),
            task.path.display().to_string(),
            "--text".into(),
            script.display().to_string(),
            "--app-root".into(),
            app_root.display().to_string(),
            "--language".into(),
            task.language.clone(),
            "--chunk-seconds".into(),
            settings.chunk_target_seconds.to_string(),
            "--backend".into(),
            settings.backend.clone(),
            "--events=json".into(),
        ]
    } else {
        vec![
            "transcribe".into(),
            "--input".into(),
            task.path.display().to_string(),
            "--app-root".into(),
            app_root.display().to_string(),
            "--language".into(),
            task.language.clone(),
            "--chunk-seconds".into(),
            settings.chunk_target_seconds.to_string(),
            "--backend".into(),
            settings.backend.clone(),
            "--events=json".into(),
        ]
    };
    if script.is_none() && settings.max_new_tokens > 0 {
        args.push("--max-new-tokens".into());
        args.push(settings.max_new_tokens.to_string());
    }
    // 输出格式：三个旗标与 transcribe 逐字同义（给到的才打开，SRT 用 --no-srt 关）。
    if settings.output_txt {
        args.push("--txt".into());
    }
    if settings.output_ass {
        args.push("--ass".into());
    }
    if !settings.output_srt {
        args.push("--no-srt".into());
    }
    // 输出落点：GUI 的「保存到源文件旁边」与自定义目录必须显式带回 CLI。
    // 缺失时 CLI 会按批处理约定把文件写进 {data-root}/output，界面设置等于没生效
    // （2026-11-14 走查实测：源目录没有产物，output/ 里却多了一份）。
    if settings.save_next_to_source {
        args.push("--save-next-to-source".into());
    } else {
        args.push("--output-dir".into());
        args.push(settings.output_dir.display().to_string());
    }
    args.push("--preset".into());
    args.push(settings.subtitle_length_preset.clone());
    if script.is_none()
        && let Some(group) = &task.hotword_group
    {
        args.push("--hotword-group".into());
        args.push(group.clone());
    }
    args
}

/// 起一个转写进程，把 stdout 的事件灌进 `tx`。
///
/// 返回的 `Child` 由调用方保存：取消就是 kill 它（进程树由 CLI 自己收尾）。
pub fn spawn(
    cli: &Path,
    settings: &Settings,
    task: &Task,
    app_root: &Path,
    tx: Sender<Msg>,
) -> std::io::Result<Child> {
    let mut child = Command::new(cli)
        .args(build_args(settings, task, app_root))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(Stdio::null())
        .spawn()?;

    let id = task.id.clone();
    if let Some(stdout) = child.stdout.take() {
        let tx = tx.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                let Ok(value) = serde_json::from_str::<serde_json::Value>(&line) else {
                    continue;
                };
                if let Some(event) = parse_event(&value) {
                    let _ = tx.send(Msg::Run {
                        id: id.clone(),
                        event,
                    });
                }
            }
            // stdout 关了：进程马上退出，这里只负责把"跑完了"这一拍叫醒界面。
            let _ = tx.send(Msg::Run {
                id: id.clone(),
                event: RunEvent::Exited,
            });
        });
    }

    Ok(child)
}

/// 把一行 `--events=json` 翻译成界面事件（纯函数，单测直接嗂事件体）。
///
/// `timing` / `total` 在 `done` **之前**发出（见 CLI 的 `timing_events`），
/// 所以耗时明细会先落进任务，再被完成事件收尾，顺序不依赖运气。
pub fn parse_event(value: &serde_json::Value) -> Option<RunEvent> {
    match value.get("event").and_then(|v| v.as_str())? {
        "stage" => Some(RunEvent::Stage {
            label: value
                .get("label")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_owned(),
            // 分段进度只在这一阶段真分了段时才有（CLI 契约：`total > 1` 才带）。
            chunk: match (
                value.get("chunk").and_then(|v| v.as_u64()),
                value.get("chunkTotal").and_then(|v| v.as_u64()),
            ) {
                (Some(cur), Some(total)) if total > 1 => Some((cur as usize, total as usize)),
                _ => None,
            },
        }),
        "timing" => Some(RunEvent::Timing {
            label: value
                .get("label")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_owned(),
            ms: value.get("ms").and_then(|v| v.as_u64()).unwrap_or(0),
        }),
        "total" => Some(RunEvent::Total {
            ms: value.get("ms").and_then(|v| v.as_u64()).unwrap_or(0),
        }),
        "done" => Some(RunEvent::Done {
            output: value
                .get("output")
                .and_then(|v| v.as_str())
                .map(PathBuf::from),
        }),
        "error" => Some(RunEvent::Failed {
            message: value
                .get("message")
                .and_then(|v| v.as_str())
                .unwrap_or(crate::i18n::t(crate::i18n::L::TASK_FAILED))
                .to_owned(),
        }),
        _ => None,
    }
}

/// 阶段事件的显示文字：有分段就带 `3/12`，没有就只报阶段名。
///
/// 用**分段**而不是阶段计划里的百分比：前者是「这一趟真跑到第几块」，
/// 后者只是阶段表上的位置（转录一开始就能报 50%，没有任何含义）。
pub fn stage_text(label: &str, chunk: Option<(usize, usize)>) -> String {
    match chunk {
        Some((cur, total)) if total > 1 => format!("{label} {cur}/{total}"),
        _ => label.to_owned(),
    }
}

/// 一条任务的运行事件。
#[derive(Debug, Clone)]
pub enum RunEvent {
    /// 阶段推进。`chunk` 是这一阶段内部的**分段进度**（转录 3/12、打轴 2/5），
    /// 没有分段就是 `None`——阶段计划里的百分比不代表真实进度，界面不显示它。
    Stage {
        label: String,
        chunk: Option<(usize, usize)>,
    },
    Done {
        output: Option<PathBuf>,
    },
    Failed {
        message: String,
    },
    /// 一个阶段的耗时（`timing` 事件）：展示用，按到达顺序聚合。
    Timing {
        label: String,
        ms: u64,
    },
    /// 整条任务的墙钟耗时（`total` 事件）。
    Total {
        ms: u64,
    },
    /// stdout 关闭（正常或被杀）。界面用它推进队列。
    Exited,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::task::Task;

    fn settings() -> Settings {
        Settings::default()
    }

    fn task() -> Task {
        Task::from_path("C:/tmp/会议录音.wav", "zh")
    }

    /// 参数表是契约：`transcribe` 子命令 + 输入 + app-root + 事件开关必须在。
    #[test]
    fn args_carry_the_cli_contract() {
        let args = build_args(&settings(), &task(), Path::new("C:/app"));
        assert_eq!(args[0], "transcribe");
        for needle in ["--input", "--app-root", "--language", "--events=json"] {
            assert!(args.iter().any(|a| a == needle), "缺少 {needle}");
        }
    }

    /// 输出落点也是契约：开「源文件旁边」要带旗标，关掉要带自定义目录。
    /// 断骨：删掉 `build_args` 里这两行的任意一支，对应断言会变红。
    #[test]
    fn output_placement_follows_settings() {
        let mut s = settings();
        s.save_next_to_source = true;
        let args = build_args(&s, &task(), Path::new("C:/app"));
        assert!(
            args.iter().any(|a| a == "--save-next-to-source"),
            "开了「源文件旁边」却没把旗标带给 CLI: {args:?}"
        );
        assert!(!args.iter().any(|a| a == "--output-dir"), "{args:?}");

        let mut s = settings();
        s.save_next_to_source = false;
        s.output_dir = std::path::PathBuf::from("C:/out");
        let args = build_args(&s, &task(), Path::new("C:/app"));
        assert!(
            args.windows(2).any(|w| w == ["--output-dir", "C:/out"]),
            "关掉后没把自定义目录带给 CLI: {args:?}"
        );
        assert!(!args.iter().any(|a| a == "--save-next-to-source"));
    }

    /// 输出格式旗标与设置逐字一致；SRT 关闭时必须是 `--no-srt`。
    #[test]
    fn output_flags_follow_settings() {
        let mut s = settings();
        s.output_txt = true;
        s.output_ass = true;
        s.output_srt = false;
        let args = build_args(&s, &task(), Path::new("C:/app"));
        assert!(args.iter().any(|a| a == "--txt"));
        assert!(args.iter().any(|a| a == "--ass"));
        assert!(args.iter().any(|a| a == "--no-srt"));
    }

    /// 挂了文稿必须走 `align`：`--audio` + `--text`，而不是把文稿当空气的 `transcribe`。
    /// 断骨：把 `build_args` 的子命令改回恒 `transcribe`，第一条断言变红。
    #[test]
    fn a_script_task_uses_align_and_passes_the_file() {
        let core = oneasr_core::transcript::Transcript {
            text: "第一句".into(),
            kind: oneasr_core::transcript::TranscriptKind::Plain,
            original: "第一句".into(),
            encoding: None, // 测试自己造的文字，没有字节层
        };
        let mut t = task();
        t.transcript = Some(crate::app::task::StagedTranscript::from_core(
            &core,
            Some(std::path::PathBuf::from("C:/tmp/a.txt")),
        ));
        let args = build_args(&settings(), &t, Path::new("C:/app"));
        assert_eq!(args[0], "align");
        assert!(args.iter().any(|a| a == "--audio"));
        assert!(
            args.windows(2).any(|w| w == ["--text", "C:/tmp/a.txt"]),
            "{args:?}"
        );
        assert!(!args.iter().any(|a| a == "--hotword-group"));
    }

    /// 行级开关只在打开时才出现（关掉的项不能传，否则等于强制打开）。
    #[test]
    fn row_switches_are_opt_in() {
        let mut t = task();
        t.hotword_group = Some("g1".into());
        let args = build_args(&settings(), &t, Path::new("C:/app"));
        assert!(args.windows(2).any(|w| w == ["--hotword-group", "g1"]));
    }

    /// 阶段文字只有真分段时才带 `x/y`，单段的阶段不能写成「打轴 1/1」。
    ///
    /// 断骨：把 `total > 1` 这个守卫去掉，第二个断言会变红。
    #[test]
    fn stage_text_reports_chunk_only_when_it_has_more_than_one() {
        assert_eq!(stage_text("转写", Some((3, 12))), "转写 3/12");
        assert_eq!(stage_text("打轴", Some((1, 1))), "打轴");
        assert_eq!(stage_text("准备中", None), "准备中");
    }

    /// 事件解析：`timing` / `total` 不能当未知事件丢掉，否则行上永远没有耗时明细。
    /// 断骨：把 `parse_event` 里的 `"timing"` 分支删掉，第二个断言会变红。
    #[test]
    fn parses_stage_timing_and_total_events() {
        match parse_event(&serde_json::json!({
            "event": "stage", "key": "transcribing", "label": "转写",
            "chunk": 3, "chunkTotal": 12
        }))
        .expect("stage 事件没解出来")
        {
            RunEvent::Stage { label, chunk } => {
                assert_eq!(label, "转写");
                assert_eq!(chunk, Some((3, 12)));
            }
            other => panic!("阶段事件被解成了别的：{other:?}"),
        }
        // 只有一段的时候 CLI 不带这两个字段：界面显示「转写」，不是「转写 1/1」。
        match parse_event(&serde_json::json!({
            "event": "stage", "key": "aligning", "label": "打轴"
        }))
        .expect("stage 事件没解出来")
        {
            RunEvent::Stage { label, chunk } => {
                assert_eq!(label, "打轴");
                assert_eq!(chunk, None);
            }
            other => panic!("阶段事件被解成了别的：{other:?}"),
        }
        match parse_event(&serde_json::json!({
            "event": "timing", "key": "transcribing", "label": "转写", "ms": 1234
        }))
        .expect("timing 事件没解出来")
        {
            RunEvent::Timing { label, ms } => {
                assert_eq!(label, "转写");
                assert_eq!(ms, 1234);
            }
            other => panic!("耗时事件被解成了别的：{other:?}"),
        }
        match parse_event(&serde_json::json!({ "event": "total", "ms": 5678 }))
            .expect("total 事件没解出来")
        {
            RunEvent::Total { ms } => assert_eq!(ms, 5678),
            other => panic!("总耗时事件被解成了别的：{other:?}"),
        }
        assert!(parse_event(&serde_json::json!({ "event": "noise" })).is_none());
    }
}

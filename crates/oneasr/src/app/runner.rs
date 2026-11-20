use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::Sender;

use oneasr_core::settings::Settings;

use crate::app::Msg;
use crate::app::task::Task;

pub fn cli_path(app_root: &Path) -> Option<PathBuf> {
    let name = if cfg!(windows) {
        "oneasr-cli.exe"
    } else {
        "oneasr-cli"
    };
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf));
    cli_path_in(exe_dir.as_deref(), app_root, name)
}

fn cli_path_in(exe_dir: Option<&Path>, app_root: &Path, name: &str) -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(dir) = exe_dir {
        candidates.push(dir.join(name));
    }

    candidates.push(app_root.join("bin").join(name));
    candidates.push(app_root.join(name));
    candidates.into_iter().find(|path| path.is_file())
}

pub fn build_args(settings: &Settings, task: &Task, app_root: &Path) -> Vec<String> {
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
    if script.is_none() {
        args.push("--batch".into());
        args.push(settings.asr_batch_clamped().to_string());
    }

    if settings.output_txt {
        args.push("--txt".into());
    }
    if settings.output_ass {
        args.push("--ass".into());
    }
    if !settings.output_srt {
        args.push("--no-srt".into());
    }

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

pub struct ServeChild {
    child: std::process::Child,
    stdin: Option<std::process::ChildStdin>,
}

impl ServeChild {
    fn write(&mut self, value: &serde_json::Value) -> bool {
        use std::io::Write as _;
        let Some(stdin) = self.stdin.as_mut() else {
            return false;
        };
        writeln!(stdin, "{value}").is_ok() && stdin.flush().is_ok()
    }

    pub fn run(&mut self, args: &[String]) {
        let _ = self.write(&serde_json::json!({ "cmd": "run", "args": args }));
    }

    pub fn release(&mut self) {
        let _ = self.write(&serde_json::json!({ "cmd": "release" }));
    }

    /// 停：先让在跑的任务自己收尾，再让 serve 退出。
    ///
    /// `cancel` 把取消标记置上，任务在下一个解码步就返回，`shutdown` 之后的
    /// `worker.join()` 才不会被整趟任务拖住；300 ms 内没退（比如正卡在打轴那一段）
    /// 才强杀——已经落过的分块不受影响。
    pub fn kill(&mut self) {
        use std::io::Write as _;
        let _ = self.write(&serde_json::json!({ "cmd": "cancel" }));
        if let Some(mut stdin) = self.stdin.take() {
            let bytes: &[u8] = b"{\"cmd\":\"shutdown\"}
";
            let _ = stdin.write_all(bytes);
            let _ = stdin.flush();
        }

        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(300);
        while std::time::Instant::now() < deadline {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub fn spawn_serve(cli: &Path, generation: u64, tx: Sender<Msg>) -> std::io::Result<ServeChild> {
    let mut child = Command::new(cli)
        .arg("serve")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(
            std::fs::OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(oneasr_core::paths::data_dir().join("oneasr-serve.log"))
                .map(Stdio::from)
                .unwrap_or_else(|_| Stdio::null()),
        )
        .spawn()?;
    let stdin = child.stdin.take();
    if let Some(stdout) = child.stdout.take() {
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                let Ok(value) = serde_json::from_str::<serde_json::Value>(&line) else {
                    continue;
                };
                if let Some(event) = parse_event(&value) {
                    let _ = tx.send(Msg::Serve { generation, event });
                }
            }

            let _ = tx.send(Msg::Serve {
                generation,
                event: RunEvent::ServeExited,
            });
        });
    }
    Ok(ServeChild { child, stdin })
}

pub fn parse_event(value: &serde_json::Value) -> Option<RunEvent> {
    match value.get("event").and_then(|v| v.as_str())? {
        "stage" => Some(RunEvent::Stage {
            label: value
                .get("label")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_owned(),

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

            cancelled: value
                .get("cancelled")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
        }),
        "resident" => Some(RunEvent::Resident {
            asr: value.get("asr").and_then(|v| v.as_bool()).unwrap_or(false),
            aligner: value
                .get("aligner")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
        }),
        "ready" => Some(RunEvent::Ready),
        _ => None,
    }
}

pub fn stage_text(label: &str, chunk: Option<(usize, usize)>) -> String {
    match chunk {
        Some((cur, total)) if total > 1 => format!("{label} {cur}/{total}"),
        _ => label.to_owned(),
    }
}

#[derive(Debug, Clone)]
pub enum RunEvent {
    Stage {
        label: String,
        chunk: Option<(usize, usize)>,
    },
    Done {
        output: Option<PathBuf>,
    },
    Failed {
        message: String,

        cancelled: bool,
    },

    Timing {
        label: String,
        ms: u64,
    },

    Total {
        ms: u64,
    },

    Resident {
        asr: bool,
        aligner: bool,
    },

    Ready,

    ServeExited,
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

    #[test]
    fn args_carry_the_cli_contract() {
        let args = build_args(&settings(), &task(), Path::new("C:/app"));
        assert_eq!(args[0], "transcribe");
        for needle in ["--input", "--app-root", "--language", "--events=json"] {
            assert!(args.iter().any(|a| a == needle), "缺少 {needle}");
        }
        assert!(
            args.windows(2).any(|w| w == ["--batch", "1"]),
            "默认批大小要传给 CLI: {args:?}"
        );
    }

    #[test]
    fn transcribe_passes_a_raised_batch() {
        let mut s = settings();
        s.asr_batch = 4;
        let args = build_args(&s, &task(), Path::new("C:/app"));
        assert!(args.windows(2).any(|w| w == ["--batch", "4"]), "{args:?}");
    }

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

    #[test]
    fn a_script_task_uses_align_and_passes_the_file() {
        let core = oneasr_core::transcript::Transcript {
            text: "第一句".into(),
            kind: oneasr_core::transcript::TranscriptKind::Plain,
            original: "第一句".into(),
            encoding: None,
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
        assert!(
            !args.iter().any(|a| a == "--batch"),
            "对齐不读转写批大小: {args:?}"
        );
    }

    #[test]
    fn row_switches_are_opt_in() {
        let mut t = task();
        t.hotword_group = Some("g1".into());
        let args = build_args(&settings(), &t, Path::new("C:/app"));
        assert!(args.windows(2).any(|w| w == ["--hotword-group", "g1"]));
    }

    #[test]
    fn cli_path_prefers_the_sibling_binary() {
        let root = std::env::temp_dir().join(format!("oneasr-cli-path-{}", std::process::id()));
        let exe_dir = root.join("target").join("release");
        let debug_dir = root.join("target").join("debug");
        let bin_dir = root.join("bin");
        for dir in [&exe_dir, &debug_dir, &bin_dir] {
            std::fs::create_dir_all(dir).unwrap();
        }
        let name = "oneasr-cli.exe";
        std::fs::write(exe_dir.join(name), b"").unwrap();
        std::fs::write(debug_dir.join(name), b"").unwrap();
        std::fs::write(bin_dir.join(name), b"").unwrap();

        assert_eq!(
            cli_path_in(Some(&exe_dir), &root, name),
            Some(exe_dir.join(name))
        );

        std::fs::remove_file(exe_dir.join(name)).unwrap();
        assert_eq!(
            cli_path_in(Some(&exe_dir), &root, name),
            Some(bin_dir.join(name))
        );

        std::fs::remove_file(bin_dir.join(name)).unwrap();
        assert_eq!(cli_path_in(Some(&exe_dir), &root, name), None);

        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn parses_resident_ready_and_cancelled_events() {
        match parse_event(&serde_json::json!({
            "event": "error", "message": "已取消", "cancelled": true
        }))
        .expect("error 事件没解出来")
        {
            RunEvent::Failed { message, cancelled } => {
                assert_eq!(message, "已取消");
                assert!(cancelled);
            }
            other => panic!("error 事件被解成了别的：{other:?}"),
        }
        match parse_event(&serde_json::json!({
            "event": "resident", "asr": true, "aligner": false
        }))
        .expect("resident 事件没解出来")
        {
            RunEvent::Resident { asr, aligner } => {
                assert!(asr);
                assert!(!aligner);
            }
            other => panic!("resident 事件被解成了别的：{other:?}"),
        }
        assert!(matches!(
            parse_event(&serde_json::json!({ "event": "ready" })),
            Some(RunEvent::Ready)
        ));
    }

    #[test]
    fn stage_text_reports_chunk_only_when_it_has_more_than_one() {
        assert_eq!(stage_text("转写", Some((3, 12))), "转写 3/12");
        assert_eq!(stage_text("打轴", Some((1, 1))), "打轴");
        assert_eq!(stage_text("准备中", None), "准备中");
    }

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

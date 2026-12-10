//! CLI 集成契约：以真实子进程调用 oneasr-cli，验证工作流集成方依赖的行为。
//! 与 bin 内纯函数单测分工：这里断言退出码与 stdout 的真实形态。

use std::path::PathBuf;
use std::process::{Command, Output};

fn run_cli(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_oneasr-cli"))
        .args(args)
        .env("NO_COLOR", "1")
        .output()
        .expect("spawn oneasr-cli")
}

fn temp_root(tag: &str) -> PathBuf {
    let root =
        std::env::temp_dir().join(format!("oneasr-cli-contract-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("create temp root");
    root
}

#[test]
fn version_flag_prints_the_package_version_on_stdout() {
    let out = run_cli(&["--version"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(stdout.trim(), env!("CARGO_PKG_VERSION"));
}

#[test]
fn unknown_flag_is_a_usage_error_not_silent_success() {
    let root = temp_root("unknown-flag");
    let script = root.join("t.txt");
    std::fs::write(&script, "你好世界。\n").expect("write transcript");
    // --jsonn 是 --json 的拼写错误：旧行为静默输出人读文本并 exit 0。
    let out = run_cli(&[
        "transcript",
        "inspect",
        "--input",
        script.to_str().expect("utf8 path"),
        "--jsonn",
    ]);
    assert_eq!(
        out.status.code(),
        Some(2),
        "stdout: {} stderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn equals_form_is_accepted() {
    let root = temp_root("equals-form");
    let script = root.join("t.txt");
    std::fs::write(&script, "你好世界。\n").expect("write transcript");
    let arg = format!("--input={}", script.display());
    let out = run_cli(&["transcript", "inspect", &arg, "--json"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let value: serde_json::Value =
        serde_json::from_str(&stdout).expect("stdout is one JSON object");
    assert_eq!(value["lines"], 1);
}

#[test]
fn missing_input_still_emits_an_error_event() {
    let root = temp_root("missing-input");
    let missing = root.join("nope.mp4");
    let data_root = root.join("data");
    let out = run_cli(&[
        "transcribe",
        "--events=json",
        "--input",
        missing.to_str().expect("utf8 path"),
        "--app-root",
        root.to_str().expect("utf8 path"),
        "--data-root",
        data_root.to_str().expect("utf8 path"),
    ]);
    assert_eq!(out.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("\"event\":\"error\""),
        "早期失败也要在 stdout 发 error 事件，实际 stdout: {stdout}"
    );
}

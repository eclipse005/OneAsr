use std::sync::Mutex;

const MAX_TRACE_LINES: usize = 512;

static TRACE: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn flag_is_on(value: Option<&str>) -> bool {
    matches!(value, Some("1") | Some("true") | Some("TRUE") | Some("yes"))
}

pub(crate) fn env_flag(name: &str) -> bool {
    flag_is_on(std::env::var(name).ok().as_deref())
}

pub(crate) fn pipeline_trace() -> bool {
    env_flag("ONEASR_PIPELINE_TRACE")
}

fn push_bounded(lines: &mut Vec<String>, line: String) {
    if lines.len() >= MAX_TRACE_LINES {
        lines.remove(0);
    }
    lines.push(line);
}

pub(crate) fn trace_log(msg: impl AsRef<str>) {
    let msg = msg.as_ref();
    if pipeline_trace() {
        eprintln!("[pipeline] {msg}");
    }
    if let Ok(mut lines) = TRACE.lock() {
        push_bounded(&mut lines, msg.to_string());
    }
}

/// 取走上一次调用以来记下的行。
///
/// GUI worker 在管线前后各取一次：发布版 GUI 没有 stderr，任务日志里的
/// 「分块计划 / 每块 span」只能靠这条环。
pub fn take_trace() -> Vec<String> {
    match TRACE.lock() {
        Ok(mut lines) => std::mem::take(&mut *lines),
        Err(error) => std::mem::take(&mut *error.into_inner()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flag_values_match_the_documented_rule() {
        for on in ["1", "true", "TRUE", "yes"] {
            assert!(flag_is_on(Some(on)), "{on} should be on");
        }
        for off in ["0", "false", "no", "FALSE", "", "on", "Yes"] {
            assert!(!flag_is_on(Some(off)), "{off} should be off");
        }
        assert!(!flag_is_on(None), "unset should be off");
    }

    #[test]
    fn trace_ring_keeps_the_latest_lines() {
        let mut lines = Vec::new();
        for i in 0..(MAX_TRACE_LINES + 3) {
            push_bounded(&mut lines, format!("line {i}"));
        }
        assert_eq!(lines.len(), MAX_TRACE_LINES);
        assert_eq!(lines.first().map(String::as_str), Some("line 3"));
        let last = format!("line {}", MAX_TRACE_LINES + 2);
        assert_eq!(lines.last().map(String::as_str), Some(last.as_str()));
    }

    #[test]
    fn trace_ring_keeps_short_runs() {
        let mut lines = Vec::new();
        push_bounded(&mut lines, "only".into());
        assert_eq!(lines, ["only"]);
    }
}

use oneasr_core::i18n::UiLang;

const ISSUE_NEW: &str = "https://github.com/eclipse005/OneAsr/issues/new";

const URL_BUDGET: usize = 1800;

pub(crate) const DEFAULT_ISSUE_LANG: UiLang = UiLang::En;

pub(crate) struct Facts<'a> {
    pub version: &'a str,
    pub backend: &'a str,
    pub vulkan: Option<String>,
    pub dx12: Option<String>,
    pub asr_model: &'a str,
    pub aligner: &'a str,
    pub os: &'a str,
    pub cpu: &'a str,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Draft {
    pub url: String,
    pub body: String,
    pub clipboard: String,
}

pub(crate) fn draft(lang: UiLang, facts: &Facts<'_>, log: Option<&str>) -> Draft {
    let title = match lang {
        UiLang::Zh => format!(
            "{} / {} / （请一句话描述问题）",
            facts.version, facts.backend
        ),
        UiLang::En => format!(
            "{} / {} / (one line: what went wrong)",
            facts.version, facts.backend
        ),
    };
    let body = body_text(lang, facts, log.is_some());
    let url = issue_url(lang, &title, &body);
    Draft {
        url,
        body,
        clipboard: log.unwrap_or_default().to_string(),
    }
}

pub(crate) fn issue_draft(facts: &Facts<'_>, log: Option<&str>) -> Draft {
    draft(DEFAULT_ISSUE_LANG, facts, log)
}

fn body_text(lang: UiLang, facts: &Facts<'_>, has_log: bool) -> String {
    let mut lines: Vec<String> = Vec::new();
    match lang {
        UiLang::Zh => {
            lines.push(format!("**版本** {}", facts.version));
            lines.push(format!("**后端** {}", facts.backend));
            if let Some(v) = &facts.vulkan {
                lines.push(format!("**Vulkan** {v}"));
            }
            if let Some(c) = &facts.dx12 {
                lines.push(format!("**DX12 编译器** {c}"));
            }
            lines.push(format!(
                "**模型** asr={}, aligner={}",
                facts.asr_model, facts.aligner
            ));
            lines.push(format!("**硬件** {} · {}", facts.os, facts.cpu));
            lines.push(String::new());
            lines.push("**复现步骤**".to_string());
            lines.push("1. ".to_string());
            lines.push("2. ".to_string());
            lines.push(String::new());
            lines.push("**日志**".to_string());
            lines.push(if has_log {
                "（完整日志已复制到剪贴板，请在这里按 Ctrl+V 粘贴）".to_string()
            } else {
                "（暂无任务日志；可把 oneasr-error.log 或 oneasr-task-*.log 拖进来）".to_string()
            });
        }
        UiLang::En => {
            lines.push(format!("**Version** {}", facts.version));
            lines.push(format!("**Backend** {}", facts.backend));
            if let Some(v) = &facts.vulkan {
                lines.push(format!("**Vulkan** {v}"));
            }
            if let Some(c) = &facts.dx12 {
                lines.push(format!("**DX12 compiler** {c}"));
            }
            lines.push(format!(
                "**Models** asr={}, aligner={}",
                facts.asr_model, facts.aligner
            ));
            lines.push(format!("**Hardware** {} · {}", facts.os, facts.cpu));
            lines.push(String::new());
            lines.push("**Steps to reproduce**".to_string());
            lines.push("1. ".to_string());
            lines.push("2. ".to_string());
            lines.push(String::new());
            lines.push("**Logs**".to_string());
            lines.push(if has_log {
                "(full log copied to the clipboard — paste it here with Ctrl+V)".to_string()
            } else {
                "(no task log yet; drag oneasr-error.log or oneasr-task-*.log in)".to_string()
            });
        }
    }
    lines.join("\n")
}

pub(crate) fn issue_url(lang: UiLang, title: &str, body: &str) -> String {
    let base = format!("{ISSUE_NEW}?title={}&body=", encode(title));
    let mut encoded = encode(body);
    if base.len() + encoded.len() > URL_BUDGET {
        let note = encode(&truncation_note(lang));
        let room = URL_BUDGET.saturating_sub(base.len() + note.len());
        let mut cut = room.min(encoded.len());
        while cut > 0 && !encoded.is_char_boundary(cut) {
            cut -= 1;
        }
        encoded.truncate(cut);
        while let Some(idx) = encoded.rfind('%') {
            if encoded.len() - idx < 3 {
                encoded.truncate(idx);
            } else {
                break;
            }
        }
        encoded.push_str(&note);
    }
    format!("{base}{encoded}")
}

pub(crate) fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3);
    for byte in text.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char);
            }
            b' ' => out.push_str("%20"),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

fn truncation_note(lang: UiLang) -> String {
    match lang {
        UiLang::Zh => "\n\n…（正文过长已截断，完整内容在剪贴板）".to_string(),
        UiLang::En => "\n\n…(body truncated; the full text is in the clipboard)".to_string(),
    }
}

fn log_truncated_note(lang: UiLang) -> String {
    match lang {
        UiLang::Zh => "\n…（日志过长已截断）\n".to_string(),
        UiLang::En => "\n…(log truncated)\n".to_string(),
    }
}

pub(crate) fn latest_task_log(lang: UiLang, dir: &std::path::Path) -> Option<String> {
    let mut newest: Option<(std::time::SystemTime, std::path::PathBuf)> = None;
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name.starts_with("oneasr-task-") || !name.ends_with(".log") {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let Ok(modified) = meta.modified() else {
            continue;
        };
        if newest.as_ref().is_none_or(|(t, _)| modified > *t) {
            newest = Some((modified, entry.path()));
        }
    }
    let (_, path) = newest?;
    let text = std::fs::read_to_string(&path).ok()?;
    let mut text = oneasr_core::paths::redact_home(&text).to_string();
    if text.len() > 256 * 1024 {
        let mut cut = 256 * 1024;
        while cut > 0 && !text.is_char_boundary(cut) {
            cut -= 1;
        }
        text.truncate(cut);
        text.push_str(&log_truncated_note(lang));
    }
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> Facts<'static> {
        Facts {
            version: "1.4.2",
            backend: "auto",
            vulkan: Some("loader ok | wgpu adapters 0".into()),
            dx12: Some("DXC".into()),
            asr_model: "Qwen3-ASR-0.6B-hf",
            aligner: "omniASR-CTC-300M-v2-hf",
            os: "Windows 11 26100",
            cpu: "AMD Ryzen 7 5800H (16 logical)",
        }
    }

    #[test]
    fn encoding_follows_rfc3986() {
        assert_eq!(encode("a b"), "a%20b");
        assert_eq!(encode("-_.~"), "-_.~");
        assert_eq!(encode("中"), "%E4%B8%AD");
        assert_eq!(encode("a/b?c#d"), "a%2Fb%3Fc%23d");
    }

    #[test]
    fn draft_fits_the_url_budget_and_points_at_the_clipboard() {
        let d = draft(UiLang::Zh, &facts(), Some("some log"));
        assert!(d.url.len() <= URL_BUDGET, "URL 超预算：{}", d.url.len());
        assert!(d.url.starts_with(ISSUE_NEW), "{}", d.url);
        assert!(d.body.contains("Ctrl+V"), "{}", d.body);
        assert_eq!(d.clipboard, "some log");
    }

    #[test]
    fn no_log_still_tells_the_user_what_to_attach() {
        let d = draft(UiLang::Zh, &facts(), None);
        assert!(d.body.contains("oneasr-task-"), "{}", d.body);
        assert!(d.clipboard.is_empty());
    }

    #[test]
    fn the_issue_draft_is_english_whatever_the_ui_language_is() {
        let sample = facts();
        let d = issue_draft(&sample, Some("some log"));
        let title = format!(
            "{} / {} / (one line: what went wrong)",
            sample.version, sample.backend
        );
        assert!(d.url.contains(&encode(&title)), "标题必须是英文：{}", d.url);
        for marker in [
            "**Version**",
            "**Backend**",
            "**Steps to reproduce**",
            "**Logs**",
        ] {
            assert!(d.body.contains(marker), "缺 {marker}：{}", d.body);
        }
        assert!(
            !d.body
                .chars()
                .any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)),
            "正文不该有中文：{}",
            d.body
        );
        assert_ne!(
            d.url,
            draft(UiLang::Zh, &sample, Some("some log")).url,
            "不能回退成跟随界面语言"
        );
    }

    #[test]
    fn oversized_body_is_truncated_on_a_safe_boundary() {
        let long = "汉".repeat(4000);
        let url = issue_url(UiLang::Zh, "t", &long);
        assert!(url.len() <= URL_BUDGET, "{}", url.len());
        assert!(
            url.contains("%EF%BC%88") || url.contains("truncated") || url.contains("%E5%B7%B2")
        );
        let bytes = url.as_bytes();
        for (i, b) in bytes.iter().enumerate() {
            if *b == b'%' {
                assert!(i + 2 < bytes.len(), "尾部留下半个转义序列");
                assert!(bytes[i + 1].is_ascii_hexdigit() && bytes[i + 2].is_ascii_hexdigit());
            }
        }
    }

    #[test]
    fn both_languages_carry_the_facts() {
        for lang in [UiLang::Zh, UiLang::En] {
            let d = draft(lang, &facts(), None);
            assert!(d.body.contains("1.4.2"), "{lang:?}: {}", d.body);
            assert!(d.body.contains("auto"), "{lang:?}: {}", d.body);
            assert!(d.body.contains("Qwen3-ASR-0.6B-hf"), "{lang:?}: {}", d.body);
        }
    }

    #[test]
    fn latest_task_log_reads_the_newest_task_log_in_the_dir() {
        let dir = std::env::temp_dir().join(format!("oneasr-feedback-log-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(latest_task_log(UiLang::Zh, &dir), None, "空目录没有日志");

        std::fs::write(dir.join("oneasr-task-old.log"), "old task").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(10));
        std::fs::write(dir.join("oneasr-task-last.log"), "new task").unwrap();
        std::fs::write(dir.join("oneasr-error.log"), "not a task log").unwrap();

        let text = latest_task_log(UiLang::Zh, &dir).expect("newest task log");
        assert!(text.contains("new task"), "{text}");
        assert!(
            !text.contains("not a task log"),
            "只认任务日志，不认错误日志: {text}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}

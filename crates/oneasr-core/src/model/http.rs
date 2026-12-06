use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::catalog::ModelDefinition;

use super::download::{FileDownloadCtx, READ_IDLE_TIMEOUT};

pub(super) fn discard_part(
    ctx: &mut FileDownloadCtx<'_>,
    part_path: &Path,
    part_bytes: u64,
    expected: u64,
) {
    let _ = std::fs::remove_file(part_path);
    ctx.subtract(part_bytes.min(expected));
}

pub(super) fn retry_backoff(attempt: u32) -> Duration {
    Duration::from_secs(1 << attempt.saturating_sub(1).min(3))
}

pub(super) fn sleep_cancellable(cancel: &AtomicBool, total: Duration) -> bool {
    let deadline = Instant::now() + total;
    while Instant::now() < deadline {
        if cancel.load(Ordering::Relaxed) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    !cancel.load(Ordering::Relaxed)
}

pub(super) fn trace_download(msg: &str) {
    if crate::diagnostics::pipeline_trace() {
        eprintln!("[download] {msg}");
    }
}

pub(crate) fn user_agent() -> String {
    let platform = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", _) => "Windows NT 10.0; Win64; x64",
        ("macos", "aarch64") => "Macintosh; Apple Silicon Mac OS X",
        ("macos", _) => "Macintosh; Intel Mac OS X",
        ("linux", "aarch64") => "X11; Linux aarch64",
        ("linux", _) => "X11; Linux x86_64",
        (other, arch) => return format!("OneAsr/{} ({other} {arch})", env!("CARGO_PKG_VERSION")),
    };
    format!(
        "Mozilla/5.0 ({platform}) OneAsr/{}",
        env!("CARGO_PKG_VERSION")
    )
}

pub(super) fn content_length_total(
    response: &reqwest::blocking::Response,
    part_bytes: u64,
) -> Option<u64> {
    if let Some(cr) = response.headers().get(reqwest::header::CONTENT_RANGE)
        && let Ok(s) = cr.to_str()
        && let Some(total) = s.rsplit('/').next()
        && let Ok(n) = total.parse::<u64>()
    {
        return Some(n);
    }
    response
        .content_length()
        .map(|len| part_bytes.saturating_add(len))
}

pub(super) fn content_range_start(response: &reqwest::blocking::Response) -> Option<u64> {
    let raw = response.headers().get(reqwest::header::CONTENT_RANGE)?;
    let text = raw.to_str().ok()?;

    let range = text.split_once(' ').map(|(_, rest)| rest).unwrap_or(text);
    range.split('-').next()?.trim().parse().ok()
}

pub(super) fn initial_bytes(definition: &ModelDefinition, model_dir: &Path) -> (u64, u64) {
    let mut downloaded = 0_u64;
    let mut total = 0_u64;
    for file in &definition.download_files {
        let target = model_dir.join(&file.file_name);
        let part = model_dir.join(format!("{}.part", file.file_name.replace('/', "_")));
        let have = if target.is_file() {
            match std::fs::metadata(&target) {
                Ok(meta) if meta.len() == file.expected_size => meta.len(),
                _ => 0,
            }
        } else {
            let part_len = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
            if part_len > file.expected_size {
                0
            } else {
                part_len
            }
        };
        downloaded = downloaded.saturating_add(have);
        total = total.saturating_add(file.expected_size);
    }
    (downloaded, total)
}

pub(super) fn download_client() -> Result<&'static reqwest::blocking::Client, String> {
    static CLIENT: OnceLock<Result<reqwest::blocking::Client, String>> = OnceLock::new();
    match CLIENT.get_or_init(|| {
        reqwest::blocking::Client::builder()
            .connect_timeout(Duration::from_secs(30))
            // blocking::ClientBuilder::timeout 是「整请求总超时」（默认 30 秒，且无 read_timeout）：
            // 大模型权重数 GB，设为 60 秒会在普通宽带下把每次下载在 60 秒处强行掐断。
            // 取消总超时上限，改用 connect_timeout + tcp_keepalive 探测死连接。
            .timeout(None)
            .tcp_keepalive(READ_IDLE_TIMEOUT)
            .user_agent(user_agent())
            .build()
            .map_err(|e| e.to_string())
    }) {
        Ok(client) => Ok(client),
        Err(e) => Err(e.clone()),
    }
}

pub(super) fn modelscope_request(
    client: &reqwest::blocking::Client,
    url: &str,
    part_bytes: u64,
) -> reqwest::blocking::RequestBuilder {
    let req = client
        .get(url)
        .header(reqwest::header::ACCEPT, "*/*")
        .header(reqwest::header::REFERER, "https://modelscope.cn/");
    if part_bytes > 0 {
        req.header(reqwest::header::RANGE, format!("bytes={part_bytes}-"))
    } else {
        req
    }
}

pub(super) fn is_success(status: reqwest::StatusCode) -> bool {
    status.is_success() || status == reqwest::StatusCode::PARTIAL_CONTENT
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::catalog::ModelDownloadFile;

    #[test]
    fn user_agent_carries_the_real_version_and_this_platform() {
        let ua = user_agent();
        assert!(
            ua.contains(concat!("OneAsr/", env!("CARGO_PKG_VERSION"))),
            "user agent must track Cargo.toml: {ua}"
        );

        let ua_lower = ua.to_ascii_lowercase();
        let os_hint = match std::env::consts::OS {
            "windows" => "windows",
            "macos" => "mac os",
            other => other,
        };
        assert!(
            ua_lower.contains(os_hint),
            "user agent must describe this OS ({os_hint}): {ua}"
        );
        assert!(
            !ua.contains("OneAsr/0.1"),
            "the hardcoded 0.1 is gone: {ua}"
        );
    }

    #[test]
    fn initial_bytes_counts_only_the_given_directory() {
        let definition = crate::model::model_definition(crate::model::ModelId::QwenAlignUltra);
        let file = &definition.download_files[0];
        let base =
            std::env::temp_dir().join(format!("oneasr-initial-bytes-{}", std::process::id()));
        let given = base.join("given");
        let other = base.join("other");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&given).unwrap();
        std::fs::create_dir_all(&other).unwrap();

        std::fs::write(other.join(&file.file_name), vec![0u8; 64]).unwrap();
        std::fs::write(
            other.join(format!("{}.part", file.file_name.replace('/', "_"))),
            vec![0u8; 64],
        )
        .unwrap();

        std::fs::write(
            given.join(format!("{}.part", file.file_name.replace('/', "_"))),
            vec![0u8; 8],
        )
        .unwrap();

        let (downloaded, total) = initial_bytes(&definition, &given);
        let full_total: u64 = definition
            .download_files
            .iter()
            .map(|f| f.expected_size)
            .sum();
        assert_eq!(downloaded, 8, "only the given directory counts");
        assert_eq!(total, full_total, "a .part never inflates the total");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn initial_bytes_ignores_wrong_size_and_oversized_parts() {
        let definition = ModelDefinition {
            id: crate::model::ModelId::Qwen3Asr06B,
            required_files: vec!["w".into()],
            download_files: vec![ModelDownloadFile {
                file_name: "w".into(),
                url: String::new(),
                expected_size: 4,
                sha256: "",
            }],
        };
        let base =
            std::env::temp_dir().join(format!("oneasr-initial-bytes-size-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);

        let exact = base.join("exact");
        let wrong = base.join("wrong");
        let part_over = base.join("part-over");
        let part_resume = base.join("part-resume");
        for dir in [&exact, &wrong, &part_over, &part_resume] {
            std::fs::create_dir_all(dir).unwrap();
        }
        std::fs::write(exact.join("w"), [0u8; 4]).unwrap();
        std::fs::write(wrong.join("w"), [0u8; 5]).unwrap();
        std::fs::write(part_over.join("w.part"), [0u8; 5]).unwrap();
        std::fs::write(part_resume.join("w.part"), [0u8; 3]).unwrap();

        assert_eq!(initial_bytes(&definition, &exact), (4, 4));
        assert_eq!(
            initial_bytes(&definition, &wrong),
            (0, 4),
            "wrong-size product is not resumable progress"
        );
        assert_eq!(
            initial_bytes(&definition, &part_over),
            (0, 4),
            "an oversized .part is discarded, not counted"
        );
        assert_eq!(initial_bytes(&definition, &part_resume), (3, 4));
        let _ = std::fs::remove_dir_all(&base);
    }
}

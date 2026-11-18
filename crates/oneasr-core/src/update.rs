use std::cmp::Ordering;
use std::time::Duration;

const LATEST_RELEASE_API: &str = "https://api.github.com/repos/eclipse005/OneAsr/releases/latest";

pub const RELEASES_PAGE: &str = "https://github.com/eclipse005/OneAsr/releases/latest";

const TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateError {
    Network,

    RateLimited,

    Http(u16),

    BadResponse,
}

impl std::fmt::Display for UpdateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Network => f.write_str("network unavailable"),
            Self::RateLimited => f.write_str("rate limited by GitHub"),
            Self::Http(code) => write!(f, "GitHub responded {code}"),
            Self::BadResponse => f.write_str("unexpected response from GitHub"),
        }
    }
}

impl std::error::Error for UpdateError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateStatus {
    UpToDate(String),

    Newer { tag: String, url: String },
}

pub fn check_latest(current: &str) -> Result<UpdateStatus, UpdateError> {
    let body = fetch_latest_release_json()?;
    let value: serde_json::Value =
        serde_json::from_str(&body).map_err(|_| UpdateError::BadResponse)?;
    let tag = value
        .get("tag_name")
        .and_then(|v| v.as_str())
        .ok_or(UpdateError::BadResponse)?;
    let url = value
        .get("html_url")
        .and_then(|v| v.as_str())
        .unwrap_or(RELEASES_PAGE);

    match compare_versions(current, tag) {
        Ordering::Less => Ok(UpdateStatus::Newer {
            tag: tag.to_string(),
            url: url.to_string(),
        }),

        Ordering::Equal | Ordering::Greater => Ok(UpdateStatus::UpToDate(current.to_string())),
    }
}

pub fn compare_versions(local: &str, remote: &str) -> Ordering {
    let (local_nums, local_pre) = split_version(local);
    let (remote_nums, remote_pre) = split_version(remote);

    let len = local_nums.len().max(remote_nums.len());
    for i in 0..len {
        let a = local_nums.get(i).copied().unwrap_or(0);
        let b = remote_nums.get(i).copied().unwrap_or(0);
        match a.cmp(&b) {
            Ordering::Equal => continue,
            other => return other,
        }
    }

    match (local_pre, remote_pre) {
        (true, false) => Ordering::Less,
        (false, true) => Ordering::Greater,
        _ => Ordering::Equal,
    }
}

fn split_version(raw: &str) -> (Vec<u64>, bool) {
    let trimmed = raw.trim();
    let trimmed = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);
    let mut nums = Vec::new();
    let mut prerelease = false;
    for (ix, part) in trimmed.split('.').enumerate() {
        if ix >= 3 {
            break;
        }
        let digits: String = part.chars().take_while(|c| c.is_ascii_digit()).collect();
        if digits.is_empty() {
            if ix == 0 {
                return (vec![0], false);
            }
            prerelease = true;
            break;
        }
        if digits.len() != part.len() {
            prerelease = true;
        }
        nums.push(digits.parse().unwrap_or(0));
    }
    if nums.is_empty() {
        nums.push(0);
    }
    (nums, prerelease)
}

fn fetch_latest_release_json() -> Result<String, UpdateError> {
    let client = reqwest::blocking::Client::builder()
        .timeout(TIMEOUT)
        .build()
        .map_err(|_| UpdateError::Network)?;
    let response = client
        .get(LATEST_RELEASE_API)
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .header(reqwest::header::USER_AGENT, user_agent())
        .send()
        .map_err(|_| UpdateError::Network)?;
    let status = response.status();
    if !status.is_success() {
        return Err(classify_status(status.as_u16()));
    }
    response.text().map_err(|_| UpdateError::Network)
}

fn classify_status(code: u16) -> UpdateError {
    match code {
        403 | 429 => UpdateError::RateLimited,
        other => UpdateError::Http(other),
    }
}

fn user_agent() -> String {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numeric_segments_decide_the_order() {
        assert_eq!(compare_versions("2.0.0", "v2.0.4"), Ordering::Less);
        assert_eq!(compare_versions("2.0.4", "v2.0.0"), Ordering::Greater);
        assert_eq!(compare_versions("2.0.0", "v2.0.0"), Ordering::Equal);

        assert_eq!(compare_versions("2.0", "v2.0.0"), Ordering::Equal);
        assert_eq!(compare_versions("2.1", "v2.0.9"), Ordering::Greater);

        assert_eq!(compare_versions("2.0.9", "v2.0.10"), Ordering::Less);
    }

    #[test]
    fn prereleases_sort_before_the_release() {
        assert_eq!(compare_versions("2.0.0-rc1", "v2.0.0"), Ordering::Less);
        assert_eq!(compare_versions("2.0.0", "v2.0.0-beta"), Ordering::Greater);
        assert_eq!(compare_versions("2.0.0-rc1", "v2.0.0-rc2"), Ordering::Equal);
    }

    #[test]
    fn garbage_versions_never_report_an_update() {
        assert_eq!(
            compare_versions("2.0.0", "not-a-version"),
            Ordering::Greater
        );
        assert_eq!(compare_versions("0.0.0", "not-a-version"), Ordering::Equal);
        assert_eq!(compare_versions("", ""), Ordering::Equal);

        assert_eq!(compare_versions("2.0.0", "v2.0.0.12345"), Ordering::Equal);
    }

    #[test]
    fn http_statuses_map_to_short_causes() {
        assert_eq!(classify_status(403), UpdateError::RateLimited);
        assert_eq!(classify_status(429), UpdateError::RateLimited);
        assert_eq!(classify_status(404), UpdateError::Http(404));
        assert_eq!(classify_status(500), UpdateError::Http(500));

        assert_eq!(
            UpdateError::RateLimited.to_string(),
            "rate limited by GitHub"
        );
        assert_eq!(UpdateError::Http(500).to_string(), "GitHub responded 500");
    }

    #[test]
    fn a_release_payload_mapsto_newer_and_url() {
        let value: serde_json::Value = serde_json::from_str(
            r#"{"tag_name":"v2.0.4","html_url":"https://github.com/eclipse005/OneAsr/releases/tag/v2.0.4"}"#,
        )
        .unwrap();
        let tag = value["tag_name"].as_str().unwrap();
        assert_eq!(compare_versions("2.0.0", tag), Ordering::Less);
        assert_eq!(
            value["html_url"].as_str().unwrap(),
            "https://github.com/eclipse005/OneAsr/releases/tag/v2.0.4"
        );
    }
}

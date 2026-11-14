//! 版本检查：问一次 GitHub 的最新 release，只**比较**与本地的版本号。
//!
//! 产品口径（用户 2026-11-13 拍板）：**不做在线更新**，只做「有没有新版本」的检测，
//! 检测到就把用户引到 GitHub 的 release 页面，下载与安装仍由用户手动完成。
//!
//! 因此这个模块刻意只做两件事：
//!
//! * [`compare_versions`]：纯函数，比较 `v2.0.0` 这种 tag 与本地版本；
//! * [`fetch_latest_tag`]：一次 GET，8 秒超时，失败把原因带回去，不做重试与缓存。
//!
//! 不做的事（同样是有意的）：
//!
//! * 不自动下载、不替换文件、不静默安装——那会把「发版 → 用户下载安装包」变成
//!   一条需要签名与回滚的更新通道，超出这个项目的范围；
//! * 不在启动时后台联网：调用点只有一个（设置 → 系统 页的那个按钮），
//!   用户没点就一个包都不发；
//! * 不把结果写盘：每次点都重新问，避免「昨天查过、今天拿旧结果」。
//!
//! 网络异常一律当「查不到」而不是「有新版本」：宁可让用户点一次重试，也不误报。

use std::cmp::Ordering;
use std::time::Duration;

/// GitHub 上本项目最新的 release（API，未认证限流 60 次/小时/IP）。
///
/// 手动检查完全够用；如果将来改成启动时检查，要换成 `HEAD /releases/latest`
/// 读 302 的 `Location`（不占 API 配额）。
const LATEST_RELEASE_API: &str = "https://api.github.com/repos/eclipse005/OneAsr/releases/latest";

/// 用户点「下载」时打开的页面：给人看的 release 列表，不是 API。
pub const RELEASES_PAGE: &str = "https://github.com/eclipse005/OneAsr/releases/latest";

/// 一次检查最多等多久。慢网宁可先失败让用户重试，也不让按钮转半分钟。
const TIMEOUT: Duration = Duration::from_secs(8);

/// 检查失败的原因（分类，不把原始英文错误直接抛给界面）。
///
/// 界面只需要一句人话；原始细节记日志就够——把 `reqwest` 的整段报错贴到设置页里，
/// 用户读不懂，还会把布局撑坏（实测过）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateError {
    /// 连不上：断网、DNS 失败、代理不可用、超时。
    Network,
    /// GitHub 的未认证限流（60 次/小时/IP，403 或 429）。
    RateLimited,
    /// 其它非 2xx 状态码。
    Http(u16),
    /// 响应不是预期形状（不是 JSON / 没有 `tag_name`）。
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

/// 检查结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateStatus {
    /// 远端没有比本地更新的版本；带本地版本号，界面直接显示。
    UpToDate(String),
    /// 远端有更新的版本；`tag` 是远端原始 tag（`v2.0.4`），`url` 是它的 release 页。
    Newer { tag: String, url: String },
}

/// 问一次 GitHub：远端有比 `current` 更新的版本吗？
///
/// `current` 用 `env!("CARGO_PKG_VERSION")`（`Cargo.toml` 是唯一出处）。
/// 网络失败、响应不是 JSON、没有 `tag_name` —— 都返回 `Err(原因)`，绝不猜。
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
        // 远端比本地新（或者是本地更旧）才算「有新版本」。
        Ordering::Less => Ok(UpdateStatus::Newer {
            tag: tag.to_string(),
            url: url.to_string(),
        }),
        // 相同、或者远端更旧（本地跑的是未发布的构建）都按最新处理。
        Ordering::Equal | Ordering::Greater => Ok(UpdateStatus::UpToDate(current.to_string())),
    }
}

/// 比较两个版本串，返回 `local` 相对 `remote` 的顺序。
///
/// 规则（够用就好，不引 semver crate）：
///
/// * 前面可有可无 `v` / `V`；
/// * 取点分段，逐段按数字比，缺的段当 0（`2.0` == `2.0.0`）；
/// * 段里不是纯数字（`2.0.0-rc1`、`2.0.0-beta`）视为**预发布**，
///   同前缀时预发布比正式版旧（`2.0.0-rc1` < `2.0.0`）；
/// * 完全解析不出来的串按「0」处理，宁可少报也不误报。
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
    // 数字段相同：正式版 > 预发布。
    match (local_pre, remote_pre) {
        (true, false) => Ordering::Less,
        (false, true) => Ordering::Greater,
        _ => Ordering::Equal,
    }
}

/// `(数字段, 是否预发布)`。
fn split_version(raw: &str) -> (Vec<u64>, bool) {
    let trimmed = raw.trim();
    let trimmed = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);
    let mut nums = Vec::new();
    let mut prerelease = false;
    for (ix, part) in trimmed.split('.').enumerate() {
        // 只看前三段；再多也不是版本号（`2.0.0.12345` 那种构建号不参与比较）。
        if ix >= 3 {
            break;
        }
        let digits: String = part.chars().take_while(|c| c.is_ascii_digit()).collect();
        if digits.is_empty() {
            // 第一段就不是数字：整串当成 0，不猜。
            if ix == 0 {
                return (vec![0], false);
            }
            prerelease = true;
            break;
        }
        if digits.len() != part.len() {
            // `0-rc1`：数字后面还有东西 → 预发布。
            prerelease = true;
        }
        nums.push(digits.parse().unwrap_or(0));
    }
    if nums.is_empty() {
        nums.push(0);
    }
    (nums, prerelease)
}

/// 真正发请求的那一步，单独拆出来：单测只测纯逻辑，这里不参与。
fn fetch_latest_release_json() -> Result<String, UpdateError> {
    let client = reqwest::blocking::Client::builder()
        .timeout(TIMEOUT)
        .build()
        .map_err(|_| UpdateError::Network)?;
    let response = client
        .get(LATEST_RELEASE_API)
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        // GitHub 要求带 UA，否则直接 403。
        .header(reqwest::header::USER_AGENT, user_agent())
        .send()
        .map_err(|_| UpdateError::Network)?;
    let status = response.status();
    if !status.is_success() {
        return Err(classify_status(status.as_u16()));
    }
    response.text().map_err(|_| UpdateError::Network)
}

/// 非 2xx 状态码 → 分类。`403` / `429` 都是限流：未认证的 GitHub API 用 403。
fn classify_status(code: u16) -> UpdateError {
    match code {
        403 | 429 => UpdateError::RateLimited,
        other => UpdateError::Http(other),
    }
}

/// 与模型下载同一个 UA 口径：`Mozilla/5.0 (<platform>) OneAsr/<version>`。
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

    /// 断骨：把 `a.cmp(&b)` 改成 `b.cmp(&a)`，前两条立刻变红。
    #[test]
    fn numeric_segments_decide_the_order() {
        assert_eq!(compare_versions("2.0.0", "v2.0.4"), Ordering::Less);
        assert_eq!(compare_versions("2.0.4", "v2.0.0"), Ordering::Greater);
        assert_eq!(compare_versions("2.0.0", "v2.0.0"), Ordering::Equal);
        // 缺段按 0 补。
        assert_eq!(compare_versions("2.0", "v2.0.0"), Ordering::Equal);
        assert_eq!(compare_versions("2.1", "v2.0.9"), Ordering::Greater);
        // 大数字不按字典序：10 > 9。
        assert_eq!(compare_versions("2.0.9", "v2.0.10"), Ordering::Less);
    }

    /// 预发布比同号正式版旧；本地跑 rc、远端已发正式版 → 应该提示有新版本。
    #[test]
    fn prereleases_sort_before_the_release() {
        assert_eq!(compare_versions("2.0.0-rc1", "v2.0.0"), Ordering::Less);
        assert_eq!(compare_versions("2.0.0", "v2.0.0-beta"), Ordering::Greater);
        assert_eq!(compare_versions("2.0.0-rc1", "v2.0.0-rc2"), Ordering::Equal);
    }

    /// 解析不出来的串不猜：当 0 处理，最多漏报一次，不会误报「有新版」。
    #[test]
    fn garbage_versions_never_report_an_update() {
        assert_eq!(
            compare_versions("2.0.0", "not-a-version"),
            Ordering::Greater
        );
        assert_eq!(compare_versions("0.0.0", "not-a-version"), Ordering::Equal);
        assert_eq!(compare_versions("", ""), Ordering::Equal);
        // 构建号那种第四段不参与比较。
        assert_eq!(compare_versions("2.0.0", "v2.0.0.12345"), Ordering::Equal);
    }

    /// 限流与其它状态码分开：前者提示「稍后再试」，后者带具体状态码。
    /// 断骨：把 `403 | 429` 改成只认 `429`，第一条变红。
    #[test]
    fn http_statuses_map_to_short_causes() {
        assert_eq!(classify_status(403), UpdateError::RateLimited);
        assert_eq!(classify_status(429), UpdateError::RateLimited);
        assert_eq!(classify_status(404), UpdateError::Http(404));
        assert_eq!(classify_status(500), UpdateError::Http(500));
        // Display 是给日志看的英文短语，别改成整段 reqwest 报错。
        assert_eq!(
            UpdateError::RateLimited.to_string(),
            "rate limited by GitHub"
        );
        assert_eq!(UpdateError::Http(500).to_string(), "GitHub responded 500");
    }

    /// 真实响应形状：只认 `tag_name` / `html_url`，缺字段有明确原因。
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

//! A quiet notice when a newer Homepage release is out than the one this
//! admin was built for. A background task asks GitHub for the latest release;
//! pages never wait for it, and every failure is ignored (logged at debug).

use std::sync::RwLock;
use std::time::Duration;

/// The Homepage release this admin was built for.
pub const HOMEPAGE_TARGET: &str = "v2.10.0";

const LATEST_URL: &str = "https://api.github.com/repos/gethomepage/homepage/releases/latest";
const TIMEOUT: Duration = Duration::from_secs(5);
/// After a failed check, try again sooner.
const RETRY: Duration = Duration::from_secs(15 * 60);
const EVERY: Duration = Duration::from_secs(12 * 60 * 60);

/// The latest release tag seen so far (`None` until a check succeeds).
static LATEST: RwLock<Option<String>> = RwLock::new(None);

/// Set (or clear) the latest release tag. Only a plain `vMAJOR.MINOR.PATCH` tag is kept.
pub fn set_latest(tag: Option<&str>) {
    let tag = tag.filter(|t| parse(t).is_some()).map(str::to_string);
    *LATEST.write().unwrap_or_else(|e| e.into_inner()) = tag;
}

/// `vMAJOR.MINOR.PATCH` (the `v` required) as numbers; anything else, pre-releases included, is `None`.
fn parse(tag: &str) -> Option<(u64, u64, u64)> {
    let mut parts = tag.strip_prefix('v')?.split('.');
    let mut num = || {
        let p = parts.next()?;
        if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        p.parse::<u64>().ok()
    };
    let v = (num()?, num()?, num()?);
    parts.next().is_none().then_some(v)
}

/// Is `latest` a newer release than `target`? Unparsable or pre-release tags are never newer.
pub fn newer(latest: &str, target: &str) -> bool {
    match (parse(latest), parse(target)) {
        (Some(l), Some(t)) => l > t,
        _ => false,
    }
}

/// The `tag_name` of a GitHub "latest release" body, if it is a plain release tag.
pub fn parse_latest(body: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    let tag = v.get("tag_name")?.as_str()?;
    parse(tag)?;
    Some(tag.to_string())
}

/// The notice to render right under the top bar: empty unless a release newer than the target is known.
pub fn notice_html() -> String {
    let g = LATEST.read().unwrap_or_else(|e| e.into_inner());
    match g.as_deref() {
        Some(tag) if newer(tag, HOMEPAGE_TARGET) => format!(
            "<div class=\"update-note\" role=\"note\"><p>Homepage {tag} is out. This admin was built for {HOMEPAGE_TARGET}: anything new it adds is kept as it is, but may not be editable here yet. <a href=\"https://github.com/gethomepage/homepage/releases/tag/{tag}\" target=\"_blank\" rel=\"noopener\">Release notes</a></p></div>\n"
        ),
        _ => String::new(),
    }
}

async fn check(client: &reqwest::Client) -> Option<String> {
    let resp = client
        .get(LATEST_URL)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| tracing::debug!("update check failed: {e}"))
        .ok()?;
    if !resp.status().is_success() {
        tracing::debug!("update check: GitHub answered {}", resp.status());
        return None;
    }
    let body = resp
        .text()
        .await
        .map_err(|e| tracing::debug!("update check body failed: {e}"))
        .ok()?;
    let tag = parse_latest(&body);
    if tag.is_none() {
        tracing::debug!("update check: no usable tag_name");
    }
    tag
}

/// Check at once and then every 12 hours, without ever blocking the caller.
pub fn spawn() {
    tokio::spawn(async move {
        let client = match reqwest::Client::builder()
            .timeout(TIMEOUT)
            .user_agent("homepage-admin")
            .build()
        {
            Ok(c) => c,
            Err(e) => {
                tracing::debug!("update check disabled: {e}");
                return;
            }
        };
        loop {
            let wait = match check(&client).await {
                Some(tag) => {
                    set_latest(Some(&tag));
                    EVERY
                }
                None => RETRY,
            };
            tokio::time::sleep(wait).await;
        }
    });
}

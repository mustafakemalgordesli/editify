//! Checking for a newer Editify release on GitHub. Only the version is
//! fetched (no data about the user or their projects is sent, beyond what
//! any web request carries); downloading stays with the user, on the release
//! page. The check runs at most once a day and can be turned off.

use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use serde::Deserialize;

use crate::i18n::l;

const LATEST_API: &str =
    "https://api.github.com/repos/mustafakemalgordesli/editify/releases/latest";

/// A release newer than this build.
#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    /// "0.3.0" (without the leading v).
    pub version: String,
    /// The release's web page, where the files are downloaded.
    pub url: String,
}

#[derive(Deserialize)]
struct LatestJson {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
}

/// The latest release if it's newer than `current`.
pub fn check(current: &str) -> Result<Option<Release>> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(10)))
        .build()
        .into();
    let mut resp = agent
        .get(LATEST_API)
        .header("User-Agent", &format!("Editify/{current}"))
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| match e {
            // A private repository (or no release yet) answers 404.
            ureq::Error::StatusCode(404) => anyhow!(t!(
                "Yayın sayfasına ulaşılamıyor",
                "The release page isn't reachable"
            )),
            e => anyhow!(e),
        })?;
    let body = resp
        .body_mut()
        .read_to_string()
        .context(l("Yanıt okunamadı", "Couldn't read the reply"))?;
    parse(&body, current)
}

fn parse(body: &str, current: &str) -> Result<Option<Release>> {
    let latest: LatestJson =
        serde_json::from_str(body).context(l("Beklenmeyen yanıt", "Unexpected reply"))?;
    if latest.draft || latest.prerelease {
        return Ok(None);
    }
    let version = latest.tag_name.trim_start_matches('v').to_string();
    Ok(is_newer(&version, current).then_some(Release {
        version,
        url: latest.html_url,
    }))
}

/// Whether `version` ("1.2.3", or "v1.2.3") is newer than `current`.
/// Anything that isn't three numbers is never newer.
pub fn is_newer(version: &str, current: &str) -> bool {
    match (parse_version(version), parse_version(current)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

fn parse_version(v: &str) -> Option<(u64, u64, u64)> {
    let mut parts = v.trim().trim_start_matches('v').split('.');
    let mut next = || parts.next()?.parse::<u64>().ok();
    let version = (next()?, next()?, next()?);
    parts.next().is_none().then_some(version)
}

/// Whether the daily automatic check is due (`last` is a Unix time).
pub fn due(last: u64, now: u64) -> bool {
    now.saturating_sub(last) >= 20 * 3600 || last > now
}

pub fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions() {
        assert!(is_newer("0.3.0", "0.2.0"));
        assert!(is_newer("v0.2.1", "0.2.0"));
        assert!(is_newer("1.0.0", "0.99.99"));
        assert!(is_newer("0.10.0", "0.9.0"), "numbers, not text");
        assert!(!is_newer("0.2.0", "0.2.0"));
        assert!(!is_newer("0.1.9", "0.2.0"));
        assert!(!is_newer("0.3.0-beta", "0.2.0"));
        assert!(!is_newer("nightly", "0.2.0"));
    }

    #[test]
    fn reads_the_github_reply() {
        let reply = |tag: &str, pre: bool| {
            format!(
                r#"{{"tag_name":"{tag}","html_url":"https://example.com/r/{tag}","draft":false,"prerelease":{pre},"assets":[]}}"#
            )
        };
        assert_eq!(
            parse(&reply("v0.3.0", false), "0.2.0").unwrap(),
            Some(Release {
                version: "0.3.0".into(),
                url: "https://example.com/r/v0.3.0".into()
            })
        );
        assert_eq!(parse(&reply("v0.2.0", false), "0.2.0").unwrap(), None);
        assert_eq!(parse(&reply("v0.3.0", true), "0.2.0").unwrap(), None);
        assert!(parse("<html>", "0.2.0").is_err());
    }

    #[test]
    fn checks_once_a_day() {
        assert!(due(0, 100_000));
        assert!(!due(100_000, 100_000 + 3600));
        assert!(due(100_000, 100_000 + 21 * 3600));
        assert!(due(200_000, 100_000), "a clock set back doesn't block it");
    }
}

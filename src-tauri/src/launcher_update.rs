//! Launcher update notifications.
//!
//! The launcher reads public release metadata of its own official repository,
//! compares versions and tells the user. It sends no identifiers or usage data
//! and only contacts the network when the user checks manually or has opted in
//! to the daily automatic check. Installing is `launcher_install.rs`.
//!
//! Every URL shown to the user is rebuilt here from validated tag and asset
//! names. A URL taken from the API response is never trusted or opened.

use crate::tools::Tools;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::cmp::Ordering;
use std::path::Path;
use std::process::Stdio;

/// The only repository the launcher ever queries.
pub const OFFICIAL_REPO: &str = "Benflex1/VI-Launcher";
pub const INSTALLED: &str = env!("CARGO_PKG_VERSION");
/// The releases of [`OFFICIAL_REPO`] by its number, because the address with its
/// name answers with a redirect, which is not followed, once it is renamed.
const RELEASES: &str = "https://api.github.com/repositories/1490209194/releases?per_page=30";
pub const DOCUMENT: &str = "launcher-update.json";
const STATE_VERSION: u32 = 1;
const MAX_NOTES: usize = 6000;
const MAX_ASSETS: usize = 12;
/// Automatic checks run at most this often, and back off after a failure.
pub const AUTO_INTERVAL: u64 = 24 * 3600;
pub const FAILURE_BACKOFF: u64 = 6 * 3600;
pub const REMIND_AFTER: u64 = 3 * 24 * 3600;

pub fn endpoint() -> String {
    RELEASES.to_owned()
}

fn releases_prefix() -> String {
    format!("https://github.com/{OFFICIAL_REPO}/releases/")
}

// --- Semantic versions -------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
enum Identifier {
    Numeric(u64),
    Text(String),
}

impl Ord for Identifier {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Numeric(a), Self::Numeric(b)) => a.cmp(b),
            // Numeric identifiers always have lower precedence than text.
            (Self::Numeric(_), Self::Text(_)) => Ordering::Less,
            (Self::Text(_), Self::Numeric(_)) => Ordering::Greater,
            (Self::Text(a), Self::Text(b)) => a.cmp(b),
        }
    }
}

impl PartialOrd for Identifier {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// A SemVer 2.0 version. Build metadata is accepted and ignored, as the
/// specification requires for precedence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    core: [u64; 3],
    pre: Vec<Identifier>,
}

impl Version {
    /// Parses `1.2.3`, `v1.2.3-beta.1` or `1.2.3+build`. Anything that is not
    /// valid SemVer (extra parts, leading zeros, empty identifiers) is `None`.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let text = text.strip_prefix('v').unwrap_or(text);
        let text = text.split_once('+').map_or(text, |(version, build)| {
            // Build identifiers still have to be well formed.
            if build.is_empty()
                || !build.split('.').all(|id| {
                    !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                })
            {
                ""
            } else {
                version
            }
        });
        let (core, pre) = match text.split_once('-') {
            Some((core, pre)) => (core, Some(pre)),
            None => (text, None),
        };
        let mut numbers = core.split('.');
        let mut parsed = [0u64; 3];
        for slot in &mut parsed {
            let part = numbers.next()?;
            if part.is_empty()
                || !part.bytes().all(|b| b.is_ascii_digit())
                || (part.len() > 1 && part.starts_with('0'))
            {
                return None;
            }
            *slot = part.parse().ok()?;
        }
        if numbers.next().is_some() {
            return None;
        }
        let pre = match pre {
            None => Vec::new(),
            Some(pre) => pre
                .split('.')
                .map(|id| {
                    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                    {
                        return None;
                    }
                    if id.bytes().all(|b| b.is_ascii_digit()) {
                        if id.len() > 1 && id.starts_with('0') {
                            return None;
                        }
                        id.parse().ok().map(Identifier::Numeric)
                    } else {
                        Some(Identifier::Text(id.to_owned()))
                    }
                })
                .collect::<Option<Vec<_>>>()?,
        };
        Some(Self { core: parsed, pre })
    }

    /// Like [`Self::parse`] for the tags of other projects, which leave parts
    /// out: `v1.4-rc.1` is `1.4.0-rc.1`.
    pub fn of_tag(tag: &str) -> Option<Self> {
        let end = tag.find(['-', '+']).unwrap_or(tag.len());
        let (core, rest) = tag.split_at(end);
        let missing = 2_usize.checked_sub(core.matches('.').count())?;
        Self::parse(&format!("{core}{}{rest}", ".0".repeat(missing)))
    }

    pub fn is_prerelease(&self) -> bool {
        !self.pre.is_empty()
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        self.core
            .cmp(&other.core)
            .then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                // A release outranks any of its pre-releases.
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => self.pre.cmp(&other.pre),
            })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

// --- Channels and releases ---------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    /// Only final releases.
    Stable,
    /// Pre-releases and final releases, whichever is newest.
    Prerelease,
}

impl Channel {
    /// Installed pre-releases follow pre-releases by default; final releases
    /// follow final releases only.
    pub fn default_for(installed: &Version) -> Self {
        if installed.is_prerelease() {
            Self::Prerelease
        } else {
            Self::Stable
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Release {
    pub tag: String,
    pub version: String,
    pub name: String,
    pub prerelease: bool,
    pub published_at: String,
    pub notes: String,
    pub page_url: String,
    pub assets: Vec<Asset>,
}

fn safe_segment(segment: &str) -> bool {
    !segment.is_empty()
        && segment.len() <= 100
        && segment != "."
        && segment != ".."
        && segment
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'+'))
}

/// Parses the release list, keeping only published releases whose tag is a
/// valid version. Links are rebuilt from the tag and file names.
pub fn parse_releases(body: &[u8]) -> Result<Vec<(Version, Release)>, String> {
    let items = parse_list(body, OFFICIAL_REPO)?;
    let mut releases = Vec::new();
    for item in items {
        let text = |key: &str| item.get(key).and_then(|v| v.as_str()).unwrap_or("");
        if item.get("draft").and_then(|v| v.as_bool()).unwrap_or(false) {
            continue;
        }
        let tag = text("tag_name");
        let Some(version) = Version::parse(tag).filter(|_| safe_segment(tag)) else {
            continue;
        };
        let assets = item
            .get("assets")
            .and_then(|v| v.as_array())
            .map(|list| {
                list.iter()
                    .filter_map(|asset| {
                        let name = asset.get("name")?.as_str()?;
                        safe_segment(name).then(|| Asset {
                            name: name.to_owned(),
                            url: format!("{}download/{tag}/{name}", releases_prefix()),
                            size: asset.get("size").and_then(|v| v.as_u64()).unwrap_or(0),
                        })
                    })
                    .take(MAX_ASSETS)
                    .collect()
            })
            .unwrap_or_default();
        // The flag and the version must agree before a release counts as final.
        let prerelease = item
            .get("prerelease")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
            || version.is_prerelease();
        releases.push((
            version,
            Release {
                tag: tag.to_owned(),
                version: tag.trim_start_matches('v').to_owned(),
                name: text("name").chars().take(200).collect(),
                prerelease,
                published_at: text("published_at").chars().take(40).collect(),
                notes: text("body").chars().take(MAX_NOTES).collect(),
                page_url: format!("{}tag/{tag}", releases_prefix()),
                assets,
            },
        ));
    }
    Ok(releases)
}

/// The newest release the channel allows, if it is newer than `installed`.
pub fn newer_release(
    installed: &Version,
    channel: Channel,
    releases: Vec<(Version, Release)>,
) -> Option<Release> {
    releases
        .into_iter()
        .filter(|(_, release)| channel == Channel::Prerelease || !release.prerelease)
        .max_by(|a, b| a.0.cmp(&b.0))
        .filter(|(version, _)| version > installed)
        .map(|(_, release)| release)
}

// --- Stored state ------------------------------------------------------------

/// User choices and the last result. Disposable by design: a missing,
/// malformed or newer file simply restores the privacy-preserving defaults
/// (automatic checks off), so it can never block startup.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct State {
    pub version: u32,
    pub auto_check: bool,
    /// The daily check also asks the projects of the installed runtimes and
    /// mods. Whoever agreed to a check before 0.12 agreed to GitHub only.
    pub everything: bool,
    /// A new version is also installed after the daily check, where that needs
    /// no password.
    pub auto_install: bool,
    pub channel: Option<Channel>,
    pub last_checked: Option<u64>,
    pub last_failed: Option<u64>,
    pub error: Option<String>,
    /// Newest release the channel offered at the last successful check.
    pub latest: Option<Release>,
    /// Version the user dismissed. A newer release is announced again.
    pub dismissed: Option<String>,
    pub snoozed_version: Option<String>,
    pub snoozed_until: Option<u64>,
}

impl State {
    pub fn load(data: &Path) -> Self {
        crate::storage::json::<Self>(&data.join(DOCUMENT))
            .ok()
            .filter(|state| state.version <= STATE_VERSION)
            .unwrap_or_default()
    }

    pub fn save(&mut self, data: &Path) -> Result<(), String> {
        self.version = STATE_VERSION;
        crate::storage::write_json(&data.join(DOCUMENT), self)
            .map_err(|error| format!("Cannot remember the update choice: {error}"))
    }

    pub fn channel(&self, installed: &Version) -> Channel {
        self.channel
            .unwrap_or_else(|| Channel::default_for(installed))
    }

    /// Whether an automatic check may contact the network right now.
    pub fn auto_due(&self, now: u64) -> bool {
        self.auto_check
            && self
                .last_checked
                .is_none_or(|at| now.saturating_sub(at) >= AUTO_INTERVAL)
            && self
                .last_failed
                .is_none_or(|at| now.saturating_sub(at) >= FAILURE_BACKOFF)
    }

    /// Applies the user's choices. A different channel invalidates the cached
    /// result, which belonged to the previous channel.
    pub fn set_preferences(
        &mut self,
        auto_check: bool,
        everything: bool,
        auto_install: bool,
        channel: Option<Channel>,
    ) {
        self.auto_check = auto_check;
        self.everything = auto_check && everything;
        self.auto_install = auto_check && auto_install;
        if self.channel != channel {
            self.channel = channel;
            self.latest = None;
            self.last_checked = None;
        }
    }

    pub fn dismiss(&mut self, version: &str, remind_later: bool, now: u64) {
        if remind_later {
            self.snoozed_version = Some(version.to_owned());
            self.snoozed_until = Some(now + REMIND_AFTER);
        } else {
            self.dismissed = Some(version.to_owned());
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    Never,
    UpToDate,
    Available,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub installed: String,
    pub installed_prerelease: bool,
    pub channel: Channel,
    pub auto_check: bool,
    pub everything: bool,
    pub auto_install: bool,
    pub endpoint: String,
    pub last_checked: Option<u64>,
    pub status: Status,
    /// The newer release, even when hidden by Dismiss or Remind later.
    pub available: Option<Release>,
    /// `dismissed` or `snoozed` when the notification is currently hidden.
    pub hidden: Option<&'static str>,
    pub snoozed_until: Option<u64>,
    pub error: Option<String>,
}

pub fn view(state: &State, installed: &Version, installed_text: &str, now: u64) -> View {
    let channel = state.channel(installed);
    // Re-check the cached release against the current channel. The cache is a
    // local document that another program (or an older/newer build) could have
    // changed; a stable-channel user must never be shown a pre-release because
    // of a stale or edited cache.
    let available = state.latest.clone().filter(|release| {
        let Some(version) = Version::parse(&release.tag) else {
            return false;
        };
        let prerelease = release.prerelease || version.is_prerelease();
        (channel == Channel::Prerelease || !prerelease) && version > *installed
    });
    let hidden = available.as_ref().and_then(|release| {
        if state.dismissed.as_deref() == Some(release.version.as_str()) {
            Some("dismissed")
        } else if state.snoozed_version.as_deref() == Some(release.version.as_str())
            && state.snoozed_until.is_some_and(|until| now < until)
        {
            Some("snoozed")
        } else {
            None
        }
    });
    View {
        installed: installed_text.to_owned(),
        installed_prerelease: installed.is_prerelease(),
        channel: state.channel(installed),
        auto_check: state.auto_check,
        everything: state.everything,
        auto_install: state.auto_install,
        endpoint: endpoint(),
        last_checked: state.last_checked,
        status: match (&available, state.last_checked) {
            (Some(_), _) => Status::Available,
            (None, Some(_)) => Status::UpToDate,
            (None, None) => Status::Never,
        },
        available,
        hidden,
        snoozed_until: state.snoozed_until.filter(|_| hidden == Some("snoozed")),
        error: state.error.clone(),
    }
}

/// Applies one check result to the state. A failure keeps the last good
/// result and records only a readable reason.
pub fn apply_check(
    state: &mut State,
    installed: &Version,
    now: u64,
    outcome: Result<Vec<u8>, String>,
) -> Result<(), String> {
    let outcome = outcome.and_then(|body| parse_releases(&body));
    match outcome {
        Ok(releases) => {
            let channel = state.channel(installed);
            // Keep the channel's newest release even when it is not newer, so
            // the page can still show what is current.
            state.latest = newer_release(installed, channel, releases);
            state.last_checked = Some(now);
            state.last_failed = None;
            state.error = None;
            Ok(())
        }
        Err(error) => {
            state.last_failed = Some(now);
            state.error = Some(error.clone());
            Err(error)
        }
    }
}

pub fn fetch(tools: &Tools) -> Result<Vec<u8>, String> {
    curl_for(
        tools,
        "Checking for launcher updates",
        &endpoint(),
        1024 * 1024,
        None,
    )
}

/// True only for a link this module built: the official repository's release
/// pages and release downloads.
pub fn is_official_link(url: &str) -> bool {
    url.strip_prefix(&releases_prefix()).is_some_and(|tail| {
        !tail.is_empty() && tail.split('/').all(safe_segment) && tail.split('/').count() <= 3
    })
}

/// Like `curl`, with the purpose named in the "curl is missing" message.
fn curl_for(
    tools: &Tools,
    purpose: &str,
    url: &str,
    max_bytes: u64,
    destination: Option<&Path>,
) -> Result<Vec<u8>, String> {
    let mut command = tools.command("curl", purpose)?;
    command
        .env_clear()
        .env("PATH", tools.path_env())
        .stdin(Stdio::null())
        .args([
            "--disable",
            "--fail",
            "--silent",
            "--show-error",
            "--proto",
            "=https",
            "--connect-timeout",
            "6",
            "--max-time",
            "35",
            "--max-filesize",
            &max_bytes.to_string(),
            "--user-agent",
            "Pierhead",
            "--request",
            "GET",
        ]);
    if let Some(path) = destination {
        command.arg("--output").arg(path);
    }
    let output = command
        .arg(url)
        .output()
        .map_err(|e| format!("HTTPS client unavailable: {e}"))?;
    if !output.status.success() {
        return Err(describe_failure(
            output.status.code(),
            &String::from_utf8_lossy(&output.stderr),
            url,
        ));
    }
    Ok(output.stdout)
}

/// Turns a failed `curl` run into one actionable sentence. The raw tool output
/// (exit codes, "curl: (22) ...") is never shown to users; HTTP statuses from
/// `--fail` are read from its message.
fn describe_failure(code: Option<i32>, stderr: &str, url: &str) -> String {
    let host = url
        .strip_prefix("https://")
        .and_then(|rest| rest.split('/').next())
        .unwrap_or("the server");
    let status = stderr
        .split("returned error:")
        .nth(1)
        .and_then(|rest| rest.split_whitespace().next())
        .and_then(|token| token.parse::<u16>().ok());
    match (status, code) {
        (Some(404 | 410), _) => format!(
            "{host} reports that this repository or release no longer exists or is private (HTTP {}). \
             It may have been renamed, removed or made private by its owner. Existing imported \
             runtimes are not affected; keep using them or check the project page.",
            status.unwrap_or(404)
        ),
        (Some(403 | 429), _) => format!(
            "{host} is limiting requests from this connection (HTTP {}). GitHub allows a small \
             number of anonymous requests per hour. Wait up to an hour and try again.",
            status.unwrap_or(403)
        ),
        (Some(401), _) => format!(
            "{host} requires sign-in for this resource (HTTP 401). Pierhead does not sign in; \
             the project may have become private."
        ),
        (Some(code @ 500..=599), _) => {
            format!("{host} is having a problem right now (HTTP {code}). Try again later.")
        }
        (Some(code), _) => format!("{host} refused the request (HTTP {code}). Try again later."),
        (None, Some(6 | 7 | 28 | 35 | 52 | 55 | 56)) => format!(
            "Cannot reach {host}. Check your internet connection, VPN or proxy and try again."
        ),
        (None, Some(60 | 58 | 77 | 83)) => format!(
            "The secure connection to {host} could not be verified. Check the system date and \
             certificate store."
        ),
        (None, Some(63)) => {
            "The download was larger than the launcher allows and was stopped.".into()
        }
        (None, _) => format!("The request to {host} failed. Check your connection and try again."),
    }
}

/// Reads a GitHub JSON list. A JSON object is GitHub's error format, so its
/// message is translated instead of leaking a deserialization error.
fn parse_list(body: &[u8], repo: &str) -> Result<Vec<Value>, String> {
    match serde_json::from_slice::<Value>(body) {
        Ok(Value::Array(items)) => Ok(items),
        Ok(Value::Object(object)) => {
            let message = object
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_ascii_lowercase();
            Err(if message.contains("rate limit") {
                "GitHub is limiting requests from this connection. Wait up to an hour and try again."
                    .to_owned()
            } else if message.contains("not found") {
                format!(
                    "The upstream project {repo} is not available. It may have been renamed, removed or made private."
                )
            } else {
                "GitHub returned an unexpected answer. Try again later.".to_owned()
            })
        }
        _ => Err("GitHub returned an unexpected answer. Try again later.".into()),
    }
}

#[cfg(test)]
mod tests {
    const API: &str = "https://api.github.com/repos/o/r/releases";

    #[test]
    fn failures_are_translated_into_actionable_sentences() {
        let cases = [
            (
                Some(22),
                "curl: (22) The requested URL returned error: 404",
                "no longer exists",
            ),
            (
                Some(22),
                "curl: (22) The requested URL returned error: 403",
                "limiting requests",
            ),
            (
                Some(22),
                "curl: (22) The requested URL returned error: 429",
                "limiting requests",
            ),
            (
                Some(22),
                "curl: (22) The requested URL returned error: 503",
                "try again later",
            ),
            (
                Some(6),
                "curl: (6) Could not resolve host: api.github.com",
                "Check your internet",
            ),
            (
                Some(28),
                "curl: (28) Operation timed out",
                "Check your internet",
            ),
            (
                Some(60),
                "curl: (60) SSL certificate problem",
                "could not be verified",
            ),
        ];
        for (code, stderr, expected) in cases {
            let message = describe_failure(code, stderr, API);
            assert!(
                message
                    .to_ascii_lowercase()
                    .contains(&expected.to_ascii_lowercase()),
                "{stderr} -> {message}"
            );
            assert!(
                !message.contains("curl"),
                "raw tool output leaked: {message}"
            );
            assert!(message.contains("api.github.com"));
        }
        assert!(describe_failure(None, "", API).contains("failed"));
    }

    #[test]
    fn github_error_objects_become_readable_messages() {
        let limited =
            br#"{"message":"API rate limit exceeded for 1.2.3.4.","documentation_url":"x"}"#;
        assert!(parse_list(limited, "o/r").unwrap_err().contains("limiting"));
        let missing = br#"{"message":"Not Found"}"#;
        let error = parse_list(missing, "o/r").unwrap_err();
        assert!(error.contains("o/r") && error.contains("not available"));
        for body in [&b"<html>502</html>"[..], b"null", br#"{"message":"weird"}"#] {
            let error = parse_list(body, "o/r").unwrap_err();
            assert!(
                !error.contains("invalid type") && !error.contains("serde"),
                "{error}"
            );
        }
        assert_eq!(parse_list(b"[]", "o/r").unwrap().len(), 0);
    }

    use super::*;

    fn v(text: &str) -> Version {
        Version::parse(text).unwrap_or_else(|| panic!("{text} should parse"))
    }

    #[test]
    fn precedence_follows_the_semver_specification() {
        // The ordered example from semver.org section 11.
        let ordered = [
            "1.0.0-alpha",
            "1.0.0-alpha.1",
            "1.0.0-alpha.beta",
            "1.0.0-beta",
            "1.0.0-beta.2",
            "1.0.0-beta.11",
            "1.0.0-rc.1",
            "1.0.0",
            "1.0.1",
            "1.1.0",
            "2.0.0",
        ];
        for pair in ordered.windows(2) {
            assert!(v(pair[0]) < v(pair[1]), "{} < {}", pair[0], pair[1]);
            assert!(v(pair[1]) > v(pair[0]));
        }
        // Numeric parts compare as numbers, not text.
        assert!(v("0.10.0") > v("0.9.9"));
        assert!(v("0.5.0-alpha.10") > v("0.5.0-alpha.2"));
        // The launcher's own history.
        assert!(v("0.5.0-alpha.2") > v("0.5.0-alpha.1"));
        assert!(v("0.5.0") > v("0.5.0-alpha.2"));
        assert!(v("0.6.0-beta.1") > v("0.5.0"));
        assert!(v("0.6.0-beta.1") < v("0.6.0"));
    }

    #[test]
    fn build_metadata_and_the_tag_prefix_do_not_change_precedence() {
        assert_eq!(v("1.2.3+build.5").cmp(&v("1.2.3")), Ordering::Equal);
        assert_eq!(v("v1.2.3"), v("1.2.3"));
        assert_eq!(v("1.2.3-rc.1+a").cmp(&v("1.2.3-rc.1+b")), Ordering::Equal);
    }

    #[test]
    fn malformed_versions_are_rejected() {
        for bad in [
            "",
            "v",
            "1",
            "1.2",
            "1.2.3.4",
            "01.2.3",
            "1.02.3",
            "1.2.3-",
            "1.2.3-01",
            "1.2.3-alpha..1",
            "1.2.3+",
            "1.2.3+a..b",
            "a.b.c",
            "1.2.x",
            "-1.2.3",
            "1.2.3 beta",
            "99999999999999999999.0.0",
            "latest",
            "nightly-2026-12-01",
        ] {
            assert!(Version::parse(bad).is_none(), "{bad:?} must not parse");
        }
        assert!(v("1.2.3-alpha-1").is_prerelease());
        assert!(!v("1.2.3").is_prerelease());
    }

    fn release(tag: &str, prerelease: bool) -> serde_json::Value {
        serde_json::json!({
            "tag_name": tag, "name": format!("Pierhead {tag}"), "prerelease": prerelease,
            "draft": false, "published_at": "2026-12-10T06:10:01Z", "body": "Notes",
            "html_url": "https://evil.test/phish",
            "assets": [{"name": "VI-Launcher-x86_64.AppImage", "size": 10,
                        "browser_download_url": "https://evil.test/a.AppImage"}],
        })
    }

    fn body(items: &[serde_json::Value]) -> Vec<u8> {
        serde_json::to_vec(items).unwrap()
    }

    fn pick(installed: &str, channel: Channel, items: &[serde_json::Value]) -> Option<String> {
        newer_release(
            &v(installed),
            channel,
            parse_releases(&body(items)).unwrap(),
        )
        .map(|release| release.tag)
    }

    #[test]
    fn stable_channel_ignores_prereleases_and_prerelease_channel_sees_them() {
        let items = [
            release("v0.6.0-beta.2", true),
            release("v0.5.1", false),
            release("v0.5.0", false),
            release("v0.6.0-beta.1", true),
        ];
        assert_eq!(
            pick("0.5.0", Channel::Stable, &items).as_deref(),
            Some("v0.5.1")
        );
        assert_eq!(
            pick("0.5.0", Channel::Prerelease, &items).as_deref(),
            Some("v0.6.0-beta.2")
        );
        // Up to date means no notification, whatever the channel.
        assert_eq!(pick("0.5.1", Channel::Stable, &items), None);
        assert_eq!(pick("0.6.0-beta.2", Channel::Prerelease, &items), None);
        // A pre-release user on the stable channel still moves to the release
        // that supersedes it, but never to an older final release.
        assert_eq!(
            pick("0.5.0-alpha.2", Channel::Stable, &items).as_deref(),
            Some("v0.5.1")
        );
        assert_eq!(pick("0.7.0-alpha.1", Channel::Stable, &items), None);
    }

    #[test]
    fn a_release_flagged_final_with_a_prerelease_tag_is_not_stable() {
        let items = [release("v0.6.0-rc.1", false)];
        assert_eq!(pick("0.5.0", Channel::Stable, &items), None);
        let flagged = [release("v0.6.0", true)];
        assert_eq!(pick("0.5.0", Channel::Stable, &flagged), None);
        assert_eq!(
            pick("0.5.0", Channel::Prerelease, &flagged).as_deref(),
            Some("v0.6.0")
        );
    }

    #[test]
    fn default_channel_follows_the_installed_build() {
        assert_eq!(
            Channel::default_for(&v("0.5.0-alpha.2")),
            Channel::Prerelease
        );
        assert_eq!(Channel::default_for(&v("1.0.0")), Channel::Stable);
        let mut state = State::default();
        assert_eq!(state.channel(&v("1.0.0")), Channel::Stable);
        state.channel = Some(Channel::Prerelease);
        assert_eq!(state.channel(&v("1.0.0")), Channel::Prerelease);
    }

    #[test]
    fn drafts_and_unparseable_tags_are_ignored() {
        let mut draft = release("v9.9.9", false);
        draft["draft"] = true.into();
        let items = [draft, release("nightly", false), release("v0.6.0", false)];
        let parsed = parse_releases(&body(&items)).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(
            pick("0.5.0", Channel::Stable, &items).as_deref(),
            Some("v0.6.0")
        );
    }

    #[test]
    fn links_come_from_validated_names_never_from_the_response() {
        let parsed = parse_releases(&body(&[release("v0.6.0", false)])).unwrap();
        let shown = &parsed[0].1;
        assert_eq!(
            shown.page_url,
            "https://github.com/Benflex1/VI-Launcher/releases/tag/v0.6.0"
        );
        assert_eq!(
            shown.assets[0].url,
            "https://github.com/Benflex1/VI-Launcher/releases/download/v0.6.0/VI-Launcher-x86_64.AppImage"
        );
        assert!(!format!("{shown:?}").contains("evil.test"));
        // Hostile names are dropped instead of being put into a URL.
        let mut hostile = release_with_asset("v0.6.1", "../../x");
        hostile["assets"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({"name": "ok.txt"}));
        let parsed = parse_releases(&body(&[hostile])).unwrap();
        assert_eq!(parsed[0].1.assets.len(), 1);
        assert_eq!(parsed[0].1.assets[0].name, "ok.txt");
        for tag in ["v1.0.0/../x", "v1.0.0?x=1", "v1.0.0#a", "v1.0.0 beta"] {
            assert!(
                parse_releases(&body(&[release(tag, false)]))
                    .unwrap()
                    .is_empty(),
                "{tag}"
            );
        }
    }

    fn release_with_asset(tag: &str, asset: &str) -> serde_json::Value {
        let mut item = release(tag, false);
        item["assets"] = serde_json::json!([{ "name": asset }]);
        item
    }

    #[test]
    fn only_official_release_links_are_recognised() {
        for good in [
            "https://github.com/Benflex1/VI-Launcher/releases/tag/v0.6.0",
            "https://github.com/Benflex1/VI-Launcher/releases/download/v0.6.0/a.AppImage",
            "https://github.com/Benflex1/VI-Launcher/releases/latest",
        ] {
            assert!(is_official_link(good), "{good}");
        }
        for bad in [
            "http://github.com/Benflex1/VI-Launcher/releases/tag/v1",
            "https://github.com/Benflex1/Other/releases/tag/v1",
            "https://github.com/Benflex1/VI-Launcher/releases/tag/../../x",
            "https://github.com/Benflex1/VI-Launcher/releases/tag/v1?x=1",
            "https://github.com/Benflex1/VI-Launcher/releases/",
            "https://github.com/Benflex1/VI-Launcher/releases/download/v1/a/b",
            "https://evil.test/https://github.com/Benflex1/VI-Launcher/releases/tag/v1",
            "-https://github.com/Benflex1/VI-Launcher/releases/tag/v1",
            "file:///etc/passwd",
        ] {
            assert!(!is_official_link(bad), "{bad}");
        }
    }

    #[test]
    fn automatic_checks_are_off_by_default_and_throttled() {
        let mut state = State::default();
        assert!(!state.auto_check && !state.auto_due(1_000_000));
        state.auto_check = true;
        assert!(state.auto_due(1_000_000));
        state.last_checked = Some(1_000_000);
        assert!(!state.auto_due(1_000_000 + AUTO_INTERVAL - 1));
        assert!(state.auto_due(1_000_000 + AUTO_INTERVAL));
        // After a failure the next automatic attempt waits, even if the last
        // success is old.
        state.last_checked = Some(1);
        state.last_failed = Some(2_000_000);
        assert!(!state.auto_due(2_000_000 + FAILURE_BACKOFF - 1));
        assert!(state.auto_due(2_000_000 + FAILURE_BACKOFF));
    }

    #[test]
    fn changing_the_channel_discards_the_result_of_the_old_one() {
        let installed = v("0.5.0");
        let mut state = State::default();
        state.set_preferences(false, false, false, Some(Channel::Prerelease));
        apply_check(
            &mut state,
            &installed,
            10,
            Ok(body(&[release("v0.6.0-beta.1", true)])),
        )
        .unwrap();
        assert!(state.latest.is_some());
        // Re-saving the same channel keeps the cache; switching clears it.
        state.set_preferences(true, false, false, Some(Channel::Prerelease));
        assert!(state.latest.is_some() && state.auto_check);
        state.set_preferences(true, false, false, Some(Channel::Stable));
        assert!(state.latest.is_none() && state.last_checked.is_none());
        assert_eq!(view(&state, &installed, "0.5.0", 11).status, Status::Never);
    }

    #[test]
    fn dismiss_hides_one_version_and_remind_later_expires() {
        let installed = v("0.5.0");
        let mut state = State::default();
        apply_check(
            &mut state,
            &installed,
            100,
            Ok(body(&[release("v0.6.0", false)])),
        )
        .unwrap();
        let shown = view(&state, &installed, "0.5.0", 100);
        assert_eq!(shown.status, Status::Available);
        assert!(shown.hidden.is_none());

        state.dismiss("0.6.0", true, 100);
        assert_eq!(
            view(&state, &installed, "0.5.0", 101).hidden,
            Some("snoozed")
        );
        assert_eq!(
            view(&state, &installed, "0.5.0", 100 + REMIND_AFTER).hidden,
            None
        );

        state.dismiss("0.6.0", false, 100);
        let hidden = view(&state, &installed, "0.5.0", 100 + REMIND_AFTER * 10);
        assert_eq!(hidden.hidden, Some("dismissed"));
        // The release is still reported so the Updates page can show it.
        assert!(hidden.available.is_some());

        // A newer release is announced again after a dismissal.
        apply_check(
            &mut state,
            &installed,
            200,
            Ok(body(&[release("v0.6.1", false)])),
        )
        .unwrap();
        assert_eq!(view(&state, &installed, "0.5.0", 200).hidden, None);
    }

    #[test]
    fn a_cached_result_is_judged_against_the_version_now_installed() {
        let mut state = State::default();
        apply_check(
            &mut state,
            &v("0.5.0"),
            100,
            Ok(body(&[release("v0.6.0", false)])),
        )
        .unwrap();
        assert!(view(&state, &v("0.5.0"), "0.5.0", 101).available.is_some());
        // After the user upgrades, the stale cache must not nag.
        let upgraded = view(&state, &v("0.6.0"), "0.6.0", 102);
        assert!(upgraded.available.is_none());
        assert_eq!(upgraded.status, Status::UpToDate);
    }

    #[test]
    fn a_cached_prerelease_is_never_offered_on_the_stable_channel() {
        let installed = v("0.5.0");
        let mut parsed = parse_releases(&body(&[release("v0.6.0-beta.1", true)])).unwrap();
        let mut state = State {
            latest: Some(parsed.remove(0).1),
            channel: Some(Channel::Stable),
            ..State::default()
        };
        let stable = view(&state, &installed, "0.5.0", 2);
        assert!(stable.available.is_none(), "{stable:?}");
        state.channel = Some(Channel::Prerelease);
        let prerelease = view(&state, &installed, "0.5.0", 2);
        assert_eq!(
            prerelease
                .available
                .as_ref()
                .map(|release| release.tag.as_str()),
            Some("v0.6.0-beta.1")
        );
    }

    #[test]
    fn failures_keep_the_last_good_result_and_record_a_readable_reason() {
        let installed = v("0.5.0");
        let mut state = State::default();
        apply_check(
            &mut state,
            &installed,
            100,
            Ok(body(&[release("v0.6.0", false)])),
        )
        .unwrap();
        let error = apply_check(
            &mut state,
            &installed,
            200,
            Err("Cannot reach api.github.com. Check your internet connection.".into()),
        )
        .unwrap_err();
        assert!(error.contains("Cannot reach"));
        assert_eq!(state.last_checked, Some(100));
        assert_eq!(state.last_failed, Some(200));
        let shown = view(&state, &installed, "0.5.0", 201);
        assert_eq!(shown.status, Status::Available);
        assert!(shown.error.unwrap().contains("Cannot reach"));
        // A later success clears the failure.
        apply_check(&mut state, &installed, 300, Ok(body(&[]))).unwrap();
        assert!(state.error.is_none() && state.last_failed.is_none());
        assert_eq!(
            view(&state, &installed, "0.5.0", 301).status,
            Status::UpToDate
        );
    }

    #[test]
    fn malformed_and_rate_limited_answers_become_readable_errors() {
        let installed = v("0.5.0");
        for (body, expected) in [
            (&b"<html>Bad gateway</html>"[..], "unexpected answer"),
            (
                br#"{"message":"API rate limit exceeded for 1.2.3.4"}"#,
                "limiting requests",
            ),
            (br#"{"message":"Not Found"}"#, "not available"),
        ] {
            let mut state = State::default();
            let error = apply_check(&mut state, &installed, 5, Ok(body.to_vec())).unwrap_err();
            assert!(error.contains(expected), "{error}");
            assert!(state.latest.is_none());
        }
    }

    #[test]
    fn a_state_that_cannot_be_saved_reports_why() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = State::default();
        let error = state.save(&dir.path().join("missing/dir")).unwrap_err();
        assert!(
            error.contains("Cannot remember the update choice"),
            "{error}"
        );
        // Failing to save never changes what was loaded.
        assert!(!State::load(&dir.path().join("missing/dir")).auto_check);
    }

    #[test]
    fn state_survives_a_restart_and_bad_files_restore_safe_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = State::default();
        state.set_preferences(true, false, false, Some(Channel::Stable));
        state.dismiss("0.6.0", false, 1);
        state.save(dir.path()).unwrap();
        let loaded = State::load(dir.path());
        assert!(loaded.auto_check);
        assert_eq!(loaded.channel, Some(Channel::Stable));
        assert_eq!(loaded.dismissed.as_deref(), Some("0.6.0"));

        // Everything else needs the daily check, and an agreement from before
        // 0.12 was about GitHub only.
        for (check, more, kept) in [(true, true, true), (false, true, false)] {
            state.set_preferences(check, more, more, None);
            assert_eq!((state.everything, state.auto_install), (kept, kept));
        }
        let older = r#"{"version":1,"autoCheck":true,"autoInstall":true}"#;
        std::fs::write(dir.path().join(DOCUMENT), older).unwrap();
        let older = State::load(dir.path());
        assert!(older.auto_check && older.auto_install && !older.everything);

        for text in ["{not json", r#"{"version":99,"autoCheck":true}"#, "[]", ""] {
            std::fs::write(dir.path().join(DOCUMENT), text).unwrap();
            let fallback = State::load(dir.path());
            assert!(!fallback.auto_check, "{text:?} must not enable checks");
        }
        assert!(!State::load(&dir.path().join("missing")).auto_check);
    }

    #[test]
    fn tags_that_leave_parts_out_are_versions_too() {
        let of = |tag| Version::of_tag(tag).unwrap();
        assert_eq!(of("v1.4"), of("1.4.0"));
        assert!(of("v1.4-rc.4") > of("v1.4-rc.3") && of("v1.4") > of("v1.4-rc.4"));
        assert!(of("v1.4-rc.1") > of("v1.3.2") && of("v2") > of("v1.9.9"));
        for tag in ["", "latest", "v1.2.3.4", "v1..2"] {
            assert_eq!(Version::of_tag(tag), None, "{tag}");
        }
    }

    /// Runs the real `curl` code path against a fake `curl` executable.
    fn fake_curl(dir: &Path, script: &str) -> Tools {
        let path = dir.join("curl");
        crate::tools::tests::program(&path, &format!("#!/bin/sh\n{script}\n"));
        Tools::new([("curl".to_owned(), path)].into())
    }

    #[test]
    fn network_failures_are_reported_without_raw_tool_output() {
        for (script, expected) in [
            (
                "echo 'curl: (6) Could not resolve host: api.github.com' >&2; exit 6",
                "Check your internet",
            ),
            (
                "echo 'curl: (28) Operation timed out' >&2; exit 28",
                "Check your internet",
            ),
            (
                "echo 'curl: (22) The requested URL returned error: 403' >&2; exit 22",
                "limiting requests",
            ),
            (
                "echo 'curl: (22) The requested URL returned error: 429' >&2; exit 22",
                "limiting requests",
            ),
            (
                "echo 'curl: (22) The requested URL returned error: 503' >&2; exit 22",
                "Try again later",
            ),
            (
                "echo 'curl: (60) SSL certificate problem' >&2; exit 60",
                "could not be verified",
            ),
        ] {
            // One directory per case avoids executing a file that was just rewritten.
            let dir = tempfile::tempdir().unwrap();
            let tools = fake_curl(dir.path(), script);
            let error = fetch(&tools).unwrap_err();
            assert!(error.contains(expected), "{script}: {error}");
            assert!(!error.contains("curl:"), "{error}");
        }
    }

    #[test]
    fn a_successful_fake_response_flows_through_the_real_fetch() {
        let dir = tempfile::tempdir().unwrap();
        let payload = String::from_utf8(body(&[release("v0.6.0", false)])).unwrap();
        // Prove the only URL requested is the official endpoint.
        let tools = fake_curl(
            dir.path(),
            &format!(
                "for last; do :; done; [ \"$last\" = '{}' ] || exit 9; cat <<'EOF'\n{payload}\nEOF",
                endpoint()
            ),
        );
        let mut state = State::default();
        apply_check(&mut state, &v("0.5.0"), 10, fetch(&tools)).unwrap();
        assert_eq!(state.latest.unwrap().tag, "v0.6.0");
    }

    #[test]
    fn a_missing_curl_explains_the_fix_for_update_checks() {
        let tools = Tools::new([("curl".to_owned(), "/nonexistent/curl".into())].into());
        let error = fetch(&tools).unwrap_err();
        assert!(
            error.contains("Checking for launcher updates") && error.contains("curl"),
            "{error}"
        );
    }

    /// Live check against the real official repository. Ignored by default so
    /// CI stays offline: `cargo test live_official -- --ignored`.
    #[test]
    #[ignore = "contacts api.github.com"]
    fn live_official_release_list_is_parsed_and_compared() {
        let tools = Tools::default();
        let body = fetch(&tools).expect("the official release list should be reachable");
        let releases = parse_releases(&body).expect("the live answer should parse");
        assert!(
            releases
                .iter()
                .any(|(_, r)| r.tag == "v0.5.0-alpha.2" && r.prerelease),
            "alpha.2 must be listed as a pre-release"
        );
        for (_, release) in &releases {
            assert!(is_official_link(&release.page_url), "{}", release.page_url);
            assert!(release.assets.iter().all(|a| is_official_link(&a.url)));
        }
        let mut state = State::default();
        // The installed alpha.2 is the newest release on the pre-release channel.
        state.set_preferences(false, false, false, Some(Channel::Prerelease));
        apply_check(&mut state, &v("0.5.0-alpha.2"), 1, Ok(body.clone())).unwrap();
        println!(
            "newest on pre-release channel after alpha.2: {:?}",
            state.latest.as_ref().map(|r| &r.tag)
        );
        // From alpha.1 the same data must announce a newer release.
        let mut older = State::default();
        older.set_preferences(false, false, false, Some(Channel::Prerelease));
        apply_check(&mut older, &v("0.5.0-alpha.1"), 1, Ok(body.clone())).unwrap();
        assert!(older.latest.is_some(), "alpha.1 must see a newer release");
        // The stable channel has no final release yet.
        let mut stable = State::default();
        stable.set_preferences(false, false, false, Some(Channel::Stable));
        apply_check(&mut stable, &v("0.5.0-alpha.1"), 1, Ok(body)).unwrap();
        println!(
            "stable channel from alpha.1: {:?}",
            stable.latest.as_ref().map(|r| &r.tag)
        );
    }

    #[test]
    fn the_installed_version_is_valid_semver() {
        assert!(Version::parse(INSTALLED).is_some(), "{INSTALLED}");
    }
}

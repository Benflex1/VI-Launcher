//! Runtime release lifecycle: discovery, verified download, safe extraction,
//! managed versioned installs, activation, rollback and removal.
//!
//! Trust model:
//! - The launcher never bundles or hosts runtime binaries. Packages come from
//!   an explicit upstream release or a user-selected local archive.
//! - A digest proves integrity, not safety. Provenance is recorded separately:
//!   [`Provenance::LauncherPinned`] when it matches a reviewed pin in a
//!   bundled adapter, [`Provenance::UpstreamVerified`] when only a checksum
//!   published next to the archive matched, and [`Provenance::LocallyRecorded`]
//!   for TOFU/local. A published checksum shows integrity against that
//!   checksum, not who published the archive, so managed installation requires
//!   the reviewed pin.
//! - Installed files are never executed during install or extraction.
//! - Managed versions live under the launcher data root. External runtime
//!   directories are referenced in place and are never deleted by removal.

use crate::research::curl;
use crate::tools::Tools;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const MAX_ARCHIVE_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Provenance {
    /// Upstream published a checksum or signature that matched.
    UpstreamVerified,
    /// The artifact matched a digest pinned in a bundled reviewed adapter.
    LauncherPinned,
    /// Digest was recorded on first use or supplied locally; not independently verified.
    LocallyRecorded,
}

impl Provenance {
    /// Classifies an actual archive digest against an upstream checksum and an
    /// optional launcher pin. A match proves integrity/provenance, not safety.
    /// The reviewed pin is independent evidence and is reported first; a
    /// published checksum only shows the download matches it.
    pub fn classify(actual: &str, upstream: Option<&str>, pinned: Option<&str>) -> Self {
        if pinned.is_some_and(|expected| verify_digest(actual, expected)) {
            return Self::LauncherPinned;
        }
        if upstream.is_some_and(|expected| verify_digest(actual, expected)) {
            return Self::UpstreamVerified;
        }
        Self::LocallyRecorded
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseAsset {
    pub name: String,
    pub url: String,
    pub size: u64,
    pub digest_url: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseInfo {
    pub tag: String,
    pub name: String,
    pub prerelease: bool,
    pub published_at: String,
    pub notes: String,
    pub assets: Vec<ReleaseAsset>,
}

/// Parses the subset of the GitHub Releases API response the launcher uses.
/// Pure so it can be tested without network access.
pub fn parse_github_releases(json_text: &str) -> Result<Vec<ReleaseInfo>, String> {
    let value: serde_json::Value =
        serde_json::from_str(json_text).map_err(|e| format!("Invalid release response: {e}"))?;
    let items = value.as_array().ok_or("Release response was not a list")?;
    let mut releases = vec![];
    for item in items {
        let get = |key: &str| {
            item.get(key)
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_owned()
        };
        let names: Vec<(String, String)> = item
            .get("assets")
            .and_then(|v| v.as_array())
            .map(|list| {
                list.iter()
                    .filter_map(|asset| {
                        let name = asset.get("name")?.as_str()?.to_owned();
                        let url = asset.get("browser_download_url")?.as_str()?.to_owned();
                        Some((name, url))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let sizes: BTreeMap<&str, u64> = item
            .get("assets")
            .and_then(|v| v.as_array())
            .map(|list| {
                list.iter()
                    .filter_map(|asset| {
                        Some((
                            asset.get("name")?.as_str()?,
                            asset.get("size").and_then(|v| v.as_u64()).unwrap_or(0),
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let mut assets = vec![];
        for (name, url) in &names {
            if checksum_file_name(name) {
                continue;
            }
            // Prefer the asset's own checksum file; fall back to a release-wide
            // SHA256SUMS list. Both are matched by exact file name later.
            let digest_url = names
                .iter()
                .find(|(candidate, _)| {
                    checksum_role(name, candidate) == Some(ChecksumFile::PerAsset)
                })
                .or_else(|| {
                    names.iter().find(|(candidate, _)| {
                        checksum_role(name, candidate) == Some(ChecksumFile::Aggregate)
                    })
                })
                .map(|(_, url)| url.clone());
            assets.push(ReleaseAsset {
                name: name.clone(),
                url: url.clone(),
                size: sizes.get(name.as_str()).copied().unwrap_or(0),
                digest_url,
            });
        }
        releases.push(ReleaseInfo {
            tag: get("tag_name"),
            name: get("name"),
            prerelease: item
                .get("prerelease")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
            published_at: get("published_at"),
            notes: item
                .get("body")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .chars()
                .take(4000)
                .collect(),
            assets,
        });
    }
    Ok(releases)
}

/// Extracts `owner/repo` from a declared GitHub project URL. Only plain
/// `https://github.com/<owner>/<repo>[/...]` URLs qualify.
pub fn github_repo(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://github.com/")?;
    let mut parts = rest.split('/');
    let (owner, name) = (parts.next()?, parts.next()?);
    let name = name.strip_suffix(".git").unwrap_or(name);
    let valid = |part: &str| {
        !part.is_empty()
            && part != "."
            && part != ".."
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    (valid(owner) && valid(name)).then(|| format!("{owner}/{name}"))
}

fn download_segment(segment: &str) -> bool {
    !segment.is_empty()
        && segment != "."
        && segment != ".."
        && segment
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '+'))
}

/// Splits a release download URL into (tag, file name) after proving it points
/// at `https://github.com/<repo>/releases/download/<tag>/<file>` exactly:
/// no credentials, ports, query, fragment, encoded or dotted path segments.
fn release_download_parts<'a>(repo: &str, url: &'a str) -> Result<(&'a str, &'a str), String> {
    let prefix = format!("https://github.com/{repo}/releases/download/");
    let matches_prefix = url.len() > prefix.len()
        && url.is_char_boundary(prefix.len())
        && url[..prefix.len()].eq_ignore_ascii_case(&prefix);
    if !matches_prefix {
        return Err(format!(
            "Refusing to download {url}: it is not a release asset of the runtime's declared project ({repo})"
        ));
    }
    let tail = &url[prefix.len()..];
    let mut segments = tail.split('/');
    match (segments.next(), segments.next(), segments.next()) {
        (Some(tag), Some(file), None) if download_segment(tag) && download_segment(file) => {
            Ok((tag, file))
        }
        _ => Err("Refusing to download an asset URL with an unexpected shape".into()),
    }
}

/// Independently validates a webview-supplied asset against the repository the
/// runtime descriptor declares. The asset and its optional checksum must be
/// files of one release of that repository; the checksum must belong to the
/// asset. Nothing the webview sends can redirect a download to another host
/// or repository.
pub fn validate_download_source(repo: &str, asset: &ReleaseAsset) -> Result<(), String> {
    let (tag, file) = release_download_parts(repo, &asset.url)?;
    if file != asset.name {
        return Err("Refusing to download: the asset name does not match its URL".into());
    }
    if let Some(digest) = &asset.digest_url {
        let (digest_tag, digest_file) = release_download_parts(repo, digest)?;
        if digest_tag != tag || checksum_role(&asset.name, digest_file).is_none() {
            return Err(
                "Refusing to use a checksum that does not belong to this asset's release".into(),
            );
        }
    }
    Ok(())
}

pub fn fetch_releases(tools: &Tools, repo: &str) -> Result<Vec<ReleaseInfo>, String> {
    if !repo
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '-' | '_' | '.'))
        || repo.matches('/').count() != 1
    {
        return Err("Invalid upstream repository".into());
    }
    let text = curl(
        tools,
        &format!("https://api.github.com/repos/{repo}/releases?per_page=20"),
        4 * 1024 * 1024,
        None,
    )?;
    parse_github_releases(&String::from_utf8_lossy(&text))
}

/// Constant-time-ish comparison for lowercase hex digests.
pub fn verify_digest(actual_hex: &str, expected_hex: &str) -> bool {
    let a = actual_hex.trim().to_ascii_lowercase();
    let e = expected_hex.trim().to_ascii_lowercase();
    a.len() == e.len()
        && a.bytes()
            .zip(e.bytes())
            .fold(0u8, |diff, (x, y)| diff | (x ^ y))
            == 0
}

/// Validates an archive entry path and returns the safe relative destination.
/// Rejects absolute paths, `..` traversal, Windows prefixes and root components.
pub fn validate_entry_path(path: &Path) -> Result<PathBuf, String> {
    use std::path::Component;
    if path.is_absolute() {
        return Err(format!("Unsafe absolute path: {}", path.display()));
    }
    for component in path.components() {
        match component {
            Component::Normal(_) => {}
            Component::ParentDir => {
                return Err(format!("Path traversal is not allowed: {}", path.display()));
            }
            Component::RootDir | Component::Prefix(_) => {
                return Err(format!("Unsafe path component: {}", path.display()));
            }
            Component::CurDir => {}
        }
    }
    Ok(path.to_path_buf())
}

/// Extracts an archive into `dest` without requiring a launcher package
/// manifest. Supports the formats real upstream projects publish: `.zip` and
/// `.tar.gz`. Delegates to the shared extractor ([`crate::archive`]), so
/// links, special files, traversal, duplicates, collisions and oversized trees
/// are rejected. Nothing is executed.
#[cfg(test)]
pub fn safe_extract_generic(archive_path: &Path, dest: &Path) -> Result<u64, String> {
    let name = archive_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    let format = crate::archive::Format::from_name(name)
        .ok_or("Unsupported archive format (expected .zip or .tar.gz)")?;
    fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    let report = crate::archive::extract(
        archive_path,
        format,
        dest,
        crate::archive::Policy::RUNTIME,
        &crate::cancel::CancelToken::new(),
    )?;
    Ok(report.total_bytes)
}

/// Downloads an asset to a temporary file and returns its path. The caller
/// decides verification and installation. A partial download is removed on
/// size/HTTP failure.
pub fn download_asset(
    tools: &Tools,
    asset: &ReleaseAsset,
    dest_dir: &Path,
) -> Result<PathBuf, String> {
    fs::create_dir_all(dest_dir).map_err(|e| e.to_string())?;
    let dest = dest_dir.join(format!(
        "{}.download",
        crate::managed::safe_version(&asset.name)?
    ));
    let result = curl(tools, &asset.url, MAX_ARCHIVE_BYTES, Some(&dest));
    if let Err(error) = result {
        let _ = fs::remove_file(&dest);
        return Err(error);
    }
    Ok(dest)
}

/// Release-wide checksum lists recognised by exact (case-insensitive) name.
const AGGREGATE_CHECKSUMS: [&str; 4] = [
    "sha256sums",
    "sha256sums.txt",
    "checksums.sha256",
    "checksums.txt",
];

/// How a checksum file relates to an asset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChecksumFile {
    /// `<asset>.sha256` or `<asset>.sha256sum`: may hold a bare digest.
    PerAsset,
    /// A release-wide list: the asset must be named exactly.
    Aggregate,
}

fn checksum_file_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".sha256")
        || lower.ends_with(".sha256sum")
        || AGGREGATE_CHECKSUMS.contains(&lower.as_str())
}

/// Whether `checksum` is a checksum file for `asset`, and of which kind.
pub fn checksum_role(asset: &str, checksum: &str) -> Option<ChecksumFile> {
    if checksum == format!("{asset}.sha256") || checksum == format!("{asset}.sha256sum") {
        return Some(ChecksumFile::PerAsset);
    }
    AGGREGATE_CHECKSUMS
        .contains(&checksum.to_ascii_lowercase().as_str())
        .then_some(ChecksumFile::Aggregate)
}

fn sha256_hex(token: &str) -> Option<String> {
    (token.len() == 64 && token.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| token.to_ascii_lowercase())
}

/// Finds the SHA-256 digest for exactly `asset` in a checksum file.
///
/// Accepted line forms are GNU (`<hex>  <name>`, `<hex> *<name>`) and BSD
/// (`SHA256 (<name>) = <hex>`). A file that consists of one bare digest is
/// accepted only for a per-asset checksum file. Names must match exactly,
/// digests must be 64 hex characters, and an asset listed twice with
/// different digests is rejected. `Ok(None)` means the asset is not listed.
pub fn parse_checksums(
    text: &str,
    asset: &str,
    kind: ChecksumFile,
) -> Result<Option<String>, String> {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect();
    if kind == ChecksumFile::PerAsset
        && let [only] = lines.as_slice()
        && !only.contains(char::is_whitespace)
    {
        return sha256_hex(only)
            .map(Some)
            .ok_or_else(|| "The upstream checksum file does not contain a SHA-256 digest".into());
    }
    let mut found: Option<String> = None;
    for line in lines {
        let (name, digest) = if let Some(rest) = line.strip_prefix("SHA256 (") {
            let Some((name, digest)) = rest.rsplit_once(") = ") else {
                continue;
            };
            (name, digest.trim())
        } else {
            let Some((digest, name)) = line.split_once(char::is_whitespace) else {
                continue;
            };
            let name = name.trim_start();
            let name = name.strip_prefix('*').unwrap_or(name);
            (name.strip_prefix("./").unwrap_or(name), digest)
        };
        if name != asset {
            continue;
        }
        let digest = sha256_hex(digest)
            .ok_or_else(|| format!("The upstream checksum for {asset} is not a SHA-256 digest"))?;
        match &found {
            Some(previous) if *previous != digest => {
                return Err(format!(
                    "The upstream checksum file lists {asset} with conflicting digests"
                ));
            }
            _ => found = Some(digest),
        }
    }
    Ok(found)
}

/// Fetches an asset's upstream checksum and returns its exact SHA-256 digest.
pub fn fetch_checksum(tools: &Tools, url: &str, asset: &str) -> Result<Option<String>, String> {
    let file = url.rsplit('/').next().unwrap_or_default();
    let kind = checksum_role(asset, file)
        .ok_or("Refusing to use a checksum that does not belong to this asset")?;
    let bytes = curl(tools, url, 1024 * 1024, None)?;
    let text = std::str::from_utf8(&bytes)
        .map_err(|_| "The upstream checksum file is not valid text".to_owned())?;
    parse_checksums(text, asset, kind)
}

/// Current active-version pointer schema. Files without a version are schema 1.
pub const ACTIVE_VERSIONS_VERSION: u32 = 2;

/// Managed-version pointers written by dataset 2 (`active-versions.json`).
/// Dataset 3 folds them into the registry and keeps the file unchanged as a
/// backup; this type is only read by the migration.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ActivePointers {
    #[serde(default = "legacy_active_versions")]
    pub version: u32,
    pub active: BTreeMap<String, String>,
    pub previous: BTreeMap<String, String>,
    /// Unknown fields written by a newer launcher are preserved.
    #[serde(flatten)]
    pub extra: BTreeMap<String, serde_json::Value>,
}

fn legacy_active_versions() -> u32 {
    1
}

impl Default for ActivePointers {
    fn default() -> Self {
        Self {
            version: ACTIVE_VERSIONS_VERSION,
            active: BTreeMap::new(),
            previous: BTreeMap::new(),
            extra: BTreeMap::new(),
        }
    }
}

impl ActivePointers {
    pub fn load(path: &Path) -> Result<Self, String> {
        match crate::storage::json::<Self>(path) {
            Ok(pointers) => {
                if pointers.version > ACTIVE_VERSIONS_VERSION {
                    return Err(format!(
                        "{} uses active-version schema {}; this launcher supports up to {}. Update VI Launcher. The file was not changed.",
                        path.display(),
                        pointers.version,
                        ACTIVE_VERSIONS_VERSION
                    ));
                }
                Ok(pointers)
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(format!(
                "Cannot read {}: {error}. The file was not changed.",
                path.display()
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;

    fn asset(url: &str, digest: Option<&str>) -> ReleaseAsset {
        ReleaseAsset {
            name: url.rsplit('/').next().unwrap().into(),
            url: url.into(),
            size: 1,
            digest_url: digest.map(str::to_owned),
        }
    }

    const REPO: &str = "owner/runtime";

    #[test]
    fn declared_repositories_are_parsed_strictly() {
        assert_eq!(
            github_repo("https://github.com/owner/runtime"),
            Some("owner/runtime".into())
        );
        assert_eq!(
            github_repo("https://github.com/owner/runtime.git/tree/main"),
            Some("owner/runtime".into())
        );
        for bad in [
            "http://github.com/owner/runtime",
            "https://github.com.evil.test/owner/runtime",
            "https://github.com/owner",
            "https://github.com/../runtime",
            "https://evil@github.com/owner/runtime",
            "ftp://github.com/owner/runtime",
        ] {
            assert_eq!(github_repo(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_genuine_release_asset_and_checksum_are_accepted() {
        let a = asset(
            "https://github.com/owner/runtime/releases/download/v1.2.3/runtime-linux.tar.gz",
            Some(
                "https://github.com/owner/runtime/releases/download/v1.2.3/runtime-linux.tar.gz.sha256",
            ),
        );
        assert!(validate_download_source(REPO, &a).is_ok());
        // GitHub treats repository names case-insensitively.
        assert!(validate_download_source("Owner/Runtime", &a).is_ok());
    }

    #[test]
    fn webview_supplied_urls_outside_the_declared_repository_are_refused() {
        let tag = "v1";
        for url in [
            "http://github.com/owner/runtime/releases/download/v1/a.tar.gz",
            "https://github.com/other/runtime/releases/download/v1/a.tar.gz",
            "https://github.com/owner/runtime-evil/releases/download/v1/a.tar.gz",
            "https://github.com.evil.test/owner/runtime/releases/download/v1/a.tar.gz",
            "https://evil.test/https://github.com/owner/runtime/releases/download/v1/a.tar.gz",
            "https://user@github.com/owner/runtime/releases/download/v1/a.tar.gz",
            "https://github.com:444/owner/runtime/releases/download/v1/a.tar.gz",
            "https://github.com/owner/runtime/releases/download/v1/a.tar.gz?x=1",
            "https://github.com/owner/runtime/releases/download/v1/a.tar.gz#frag",
            "https://github.com/owner/runtime/releases/download/v1/../a.tar.gz",
            "https://github.com/owner/runtime/releases/download/%2e%2e/a.tar.gz",
            "https://github.com/owner/runtime/releases/download/v1/sub/a.tar.gz",
            "https://github.com/owner/runtime/archive/v1.tar.gz",
            "file:///etc/passwd",
            "https://github.com/owner/runtime/releases/download/",
            "",
        ] {
            let a = ReleaseAsset {
                name: "a.tar.gz".into(),
                url: url.into(),
                size: 1,
                digest_url: None,
            };
            assert!(validate_download_source(REPO, &a).is_err(), "{url} ({tag})");
        }
    }

    #[test]
    fn a_mismatched_name_or_foreign_checksum_is_refused() {
        let url = "https://github.com/owner/runtime/releases/download/v1/a.tar.gz";
        let mut named = asset(url, None);
        named.name = "b.tar.gz".into();
        assert!(validate_download_source(REPO, &named).is_err());
        for digest in [
            "https://github.com/owner/runtime/releases/download/v2/a.tar.gz.sha256",
            "https://github.com/owner/runtime/releases/download/v1/other.tar.gz.sha256",
            "https://github.com/owner/runtime/releases/download/v1/a.tar.gz.exe",
            "https://evil.test/a.tar.gz.sha256",
        ] {
            assert!(
                validate_download_source(REPO, &asset(url, Some(digest))).is_err(),
                "{digest}"
            );
        }
    }
    #[test]
    fn traversal_and_absolute_paths_are_rejected() {
        assert!(validate_entry_path(Path::new("../escape.txt")).is_err());
        assert!(validate_entry_path(Path::new("/etc/passwd")).is_err());
        assert!(validate_entry_path(Path::new("safe/file.txt")).is_ok());
        assert!(validate_entry_path(Path::new("sub/../../escape.txt")).is_err());
    }

    #[test]
    fn legacy_active_version_pointers_are_read_strictly() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("active-versions.json");
        fs::write(
            &path,
            r#"{"active":{"a":"v1"},"previous":{},"future":true}"#,
        )
        .unwrap();
        let pointers = ActivePointers::load(&path).unwrap();
        assert_eq!(pointers.version, 1);
        assert_eq!(pointers.active["a"], "v1");
        assert_eq!(pointers.extra["future"], serde_json::json!(true));

        fs::write(&path, b"{ not json").unwrap();
        let before = fs::read(&path).unwrap();
        assert!(ActivePointers::load(&path).is_err());
        assert_eq!(fs::read(&path).unwrap(), before);

        fs::write(
            &path,
            format!(r#"{{"version":{}}}"#, ACTIVE_VERSIONS_VERSION + 1),
        )
        .unwrap();
        assert!(
            ActivePointers::load(&path)
                .unwrap_err()
                .contains("supports up to")
        );
    }

    #[test]
    fn provenance_classification_prefers_pin_then_upstream_then_local() {
        let actual = "abc";
        assert_eq!(
            Provenance::classify(actual, Some("ABC"), Some("abc")),
            Provenance::LauncherPinned
        );
        assert_eq!(
            Provenance::classify(actual, Some("ABC"), Some("zzz")),
            Provenance::UpstreamVerified
        );
        assert_eq!(
            Provenance::classify(actual, Some("wrong"), Some("abc")),
            Provenance::LauncherPinned
        );
        assert_eq!(
            Provenance::classify(actual, Some("wrong"), Some("zzz")),
            Provenance::LocallyRecorded
        );
    }

    #[test]
    fn github_release_parser_extracts_assets_and_checksums() {
        let json = r#"[{
            "tag_name": "v1.2.3", "name": "Release 1.2.3", "prerelease": false,
            "published_at": "2026-12-08T00:00:00Z", "body": "notes",
            "assets": [
                {"name": "runtime.tar.gz", "browser_download_url": "https://example/r.tar.gz", "size": 100},
                {"name": "runtime.tar.gz.sha256", "browser_download_url": "https://example/r.sha256", "size": 64}
            ]
        }]"#;
        let releases = parse_github_releases(json).unwrap();
        assert_eq!(releases.len(), 1);
        let asset = &releases[0].assets[0];
        assert_eq!(asset.name, "runtime.tar.gz");
        assert!(asset.digest_url.as_deref().unwrap().ends_with("r.sha256"));
    }

    fn build_zip(dir: &Path, entries: &[(&str, &[u8])]) -> PathBuf {
        use std::io::Write;
        let path = dir.join("upstream.zip");
        let file = File::create(&path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default();
        for (name, data) in entries {
            zip.start_file(*name, options).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap();
        path
    }

    const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    #[test]
    fn checksums_match_the_exact_asset_name_only() {
        let list = format!(
            "{B}  runtime-linux-FULL.tar.gz.old\n{B} *other.zip\n{A}  runtime-linux-FULL.tar.gz\n"
        );
        assert_eq!(
            parse_checksums(&list, "runtime-linux-FULL.tar.gz", ChecksumFile::Aggregate),
            Ok(Some(A.into()))
        );
        // A prefix or suffix of the name never matches.
        assert_eq!(
            parse_checksums(&list, "runtime-linux-FULL.tar", ChecksumFile::Aggregate),
            Ok(None)
        );
        // BSD format, binary marker and ./ prefix.
        let bsd = format!("SHA256 (runtime.zip) = {}\n", A.to_uppercase());
        assert_eq!(
            parse_checksums(&bsd, "runtime.zip", ChecksumFile::Aggregate),
            Ok(Some(A.into()))
        );
        let marked = format!("{A} *./runtime.zip\n");
        assert_eq!(
            parse_checksums(&marked, "runtime.zip", ChecksumFile::Aggregate),
            Ok(Some(A.into()))
        );
    }

    #[test]
    fn checksum_files_reject_short_conflicting_or_bare_aggregate_digests() {
        // A digest that is not exactly 64 hex characters is an error, not a
        // silent fallback to another token.
        let short = format!("{}  runtime.zip\n", &A[..40]);
        assert!(parse_checksums(&short, "runtime.zip", ChecksumFile::Aggregate).is_err());
        let conflicting = format!("{A}  runtime.zip\n{B}  runtime.zip\n");
        assert!(parse_checksums(&conflicting, "runtime.zip", ChecksumFile::Aggregate).is_err());
        let repeated = format!("{A}  runtime.zip\n{A}  runtime.zip\n");
        assert_eq!(
            parse_checksums(&repeated, "runtime.zip", ChecksumFile::Aggregate),
            Ok(Some(A.into()))
        );
        // A bare digest only counts in the asset's own checksum file.
        assert_eq!(
            parse_checksums(A, "runtime.zip", ChecksumFile::PerAsset),
            Ok(Some(A.into()))
        );
        assert_eq!(
            parse_checksums(A, "runtime.zip", ChecksumFile::Aggregate),
            Ok(None)
        );
        assert!(parse_checksums("not-a-digest", "runtime.zip", ChecksumFile::PerAsset).is_err());
        // The old parser took the first long hex token; a 32-character MD5
        // in front of the real entry no longer wins.
        let mixed = format!("{}\n{A}  runtime.zip\n", "c".repeat(32));
        assert_eq!(
            parse_checksums(&mixed, "runtime.zip", ChecksumFile::Aggregate),
            Ok(Some(A.into()))
        );
    }

    #[test]
    fn the_observed_upstream_checksum_list_shape_is_parsed() {
        // Shape of larpcity/larp v1.3.1 SHA256SUMS.txt (synthetic digests):
        // uppercase hex, CRLF, and per-variant executable lines whose names
        // carry a parenthetical. The archive and the executable digest are
        // separate entries.
        let (full, exe) = (A.to_uppercase(), B.to_uppercase());
        let list = format!(
            "{exe}  larp.exe (Windows NVIDIA)\r\n{full}  larp-v1.3.1-linux-linux-FULL.zip\r\n{B}  larp-v1.3.1-linux-linux-UPDATE.zip\r\n{exe}  larp.exe (Linux/Proton)\r\n"
        );
        assert_eq!(
            parse_checksums(
                &list,
                "larp-v1.3.1-linux-linux-FULL.zip",
                ChecksumFile::Aggregate
            ),
            Ok(Some(A.into()))
        );
        assert_eq!(
            parse_checksums(&list, "larp.exe (Linux/Proton)", ChecksumFile::Aggregate),
            Ok(Some(B.into()))
        );
        assert_eq!(
            checksum_role("x.zip", "SHA256SUMS.txt"),
            Some(ChecksumFile::Aggregate)
        );
    }

    #[test]
    fn checksum_roles_are_exact() {
        assert_eq!(
            checksum_role("a.zip", "a.zip.sha256"),
            Some(ChecksumFile::PerAsset)
        );
        assert_eq!(
            checksum_role("a.zip", "a.zip.sha256sum"),
            Some(ChecksumFile::PerAsset)
        );
        assert_eq!(
            checksum_role("a.zip", "SHA256SUMS"),
            Some(ChecksumFile::Aggregate)
        );
        assert_eq!(checksum_role("a.zip", "a.zip.sig.sha256"), None);
        assert_eq!(checksum_role("a.zip", "b.zip.sha256"), None);
    }

    #[test]
    fn a_release_wide_checksum_list_is_attached_when_no_own_file_exists() {
        let json = r#"[{
            "tag_name": "v1", "name": "v1", "prerelease": false, "published_at": "", "body": "",
            "assets": [
                {"name": "a.zip", "browser_download_url": "https://example/a.zip", "size": 1},
                {"name": "b.zip", "browser_download_url": "https://example/b.zip", "size": 1},
                {"name": "b.zip.sha256", "browser_download_url": "https://example/b.zip.sha256", "size": 1},
                {"name": "SHA256SUMS", "browser_download_url": "https://example/SHA256SUMS", "size": 1}
            ]
        }]"#;
        let releases = parse_github_releases(json).unwrap();
        let assets = &releases[0].assets;
        assert_eq!(assets.len(), 2);
        assert_eq!(
            assets[0].digest_url.as_deref(),
            Some("https://example/SHA256SUMS")
        );
        assert_eq!(
            assets[1].digest_url.as_deref(),
            Some("https://example/b.zip.sha256")
        );
    }

    #[test]
    fn generic_zip_extraction_keeps_the_archive_layout() {
        let temp = tempfile::tempdir().unwrap();
        // Real upstream FULL archives wrap everything in one top-level folder.
        let zip = build_zip(
            temp.path(),
            &[
                ("larp-v1.3.0/game.exe", b"MZ game"),
                ("larp-v1.3.0/wrap.sh", b"#!/bin/sh\nexit 0\n"),
            ],
        );
        let dest = temp.path().join("out");
        let bytes = safe_extract_generic(&zip, &dest).unwrap();
        assert!(bytes > 0);
        assert!(dest.join("larp-v1.3.0/game.exe").is_file());
    }

    #[test]
    fn generic_install_rejects_traversal_zip_entries() {
        let temp = tempfile::tempdir().unwrap();
        let zip = build_zip(temp.path(), &[("../escape.txt", b"x")]);
        let dest = temp.path().join("out");
        assert!(safe_extract_generic(&zip, &dest).is_err());
        assert!(!temp.path().join("escape.txt").exists());
    }
}

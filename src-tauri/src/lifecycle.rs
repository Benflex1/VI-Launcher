//! Runtime release lifecycle: discovery, verified download, safe extraction,
//! managed versioned installs, activation, rollback and removal.
//!
//! Trust model:
//! - The launcher never bundles or hosts runtime binaries. Packages come from
//!   an explicit upstream release or a user-selected local archive.
//! - A digest proves integrity, not safety. Provenance is recorded separately:
//!   [`Provenance::UpstreamVerified`] when the upstream published a matching
//!   checksum/signature, [`Provenance::LauncherPinned`] when it matches a
//!   bundled adapter pin, and [`Provenance::LocallyRecorded`] for TOFU/local.
//! - Installed files are never executed during install or extraction.
//! - Managed versions live under the launcher data root. External runtime
//!   directories are referenced in place and are never deleted by removal.

use crate::adapters::{Adapter, hash_file};
use crate::research::curl;
use crate::tools::Tools;
use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use tar::{Archive, EntryType};

const MAX_ARCHIVE_BYTES: u64 = 512 * 1024 * 1024;
const MAX_EXTRACTED_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const MAX_ENTRIES: u64 = 100_000;
const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024 * 1024;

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
    pub fn classify(actual: &str, upstream: Option<&str>, pinned: Option<&str>) -> Self {
        if upstream.is_some_and(|expected| verify_digest(actual, expected)) {
            return Self::UpstreamVerified;
        }
        if pinned.is_some_and(|expected| verify_digest(actual, expected)) {
            return Self::LauncherPinned;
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
        let assets = item
            .get("assets")
            .and_then(|v| v.as_array())
            .map(|list| {
                list.iter()
                    .filter_map(|asset| {
                        let name = asset.get("name")?.as_str()?.to_owned();
                        let url = asset.get("browser_download_url")?.as_str()?.to_owned();
                        let size = asset.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
                        let lower = name.to_ascii_lowercase();
                        // A sibling checksum file is the common upstream convention.
                        let digest_url = None;
                        if lower.ends_with(".sha256") || lower.ends_with(".sha256sum") {
                            return None;
                        }
                        Some(ReleaseAsset {
                            name,
                            url,
                            size,
                            digest_url,
                        })
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        // Attach a matching .sha256 asset URL to each archive asset.
        let checksum_assets: Vec<(String, String)> = item
            .get("assets")
            .and_then(|v| v.as_array())
            .map(|list| {
                list.iter()
                    .filter_map(|asset| {
                        let name = asset.get("name")?.as_str()?;
                        let url = asset.get("browser_download_url")?.as_str()?;
                        if name.to_ascii_lowercase().ends_with(".sha256")
                            || name.to_ascii_lowercase().ends_with(".sha256sum")
                        {
                            Some((name.to_owned(), url.to_owned()))
                        } else {
                            None
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        let mut assets = assets;
        for asset in &mut assets {
            let base = format!("{}.sha256", asset.name);
            if let Some((_, url)) = checksum_assets
                .iter()
                .find(|(name, _)| *name == base || name.starts_with(&format!("{}.", asset.name)))
            {
                asset.digest_url = Some(url.clone());
            }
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
        let lower = digest_file.to_ascii_lowercase();
        let own = format!("{}.", asset.name.to_ascii_lowercase());
        if digest_tag != tag
            || !(lower.starts_with(&own)
                && (lower.ends_with(".sha256") || lower.ends_with(".sha256sum")))
        {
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
/// `.tar.gz`. Every entry is path-validated; links, special files, traversal,
/// absolute paths and oversized trees are rejected. Nothing is executed.
pub fn safe_extract_generic(archive_path: &Path, dest: &Path) -> Result<u64, String> {
    fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    let name = archive_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if name.ends_with(".zip") {
        safe_extract_zip(archive_path, dest)
    } else if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
        safe_extract_targz_generic(archive_path, dest)
    } else {
        Err("Unsupported archive format (expected .zip or .tar.gz)".into())
    }
}

fn safe_extract_zip(archive_path: &Path, dest: &Path) -> Result<u64, String> {
    let file = File::open(archive_path).map_err(|e| format!("Cannot open archive: {e}"))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("Invalid ZIP: {e}"))?;
    if archive.len() as u64 > MAX_ENTRIES {
        return Err("Archive has too many entries".into());
    }
    let mut total = 0u64;
    for index in 0..archive.len() {
        let entry = archive.by_index(index).map_err(|e| e.to_string())?;
        let raw_name: String = entry.name().map_err(|e| e.to_string())?.to_string();
        let relative = match entry.enclosed_name() {
            Some(path) => path.to_owned(),
            None => {
                let raw = PathBuf::from(&raw_name);
                validate_entry_path(&raw)?;
                return Err(format!("Unsafe ZIP entry: {raw_name}"));
            }
        };
        validate_entry_path(&relative)?;
        let target = dest.join(&relative);
        if entry.is_dir() {
            fs::create_dir_all(&target).map_err(|e| e.to_string())?;
            continue;
        }
        // Reject Unix mode bits indicating a symlink or special file.
        if let Some(mode) = entry.unix_mode() {
            let kind = mode & 0o170000;
            if kind != 0 && kind != 0o100000 && kind != 0o040000 {
                return Err(format!(
                    "ZIP entry is not a regular file or directory: {raw_name}"
                ));
            }
        }
        let size = entry.size();
        if size > MAX_FILE_BYTES {
            return Err(format!("File too large in archive: {raw_name}"));
        }
        total = total.saturating_add(size);
        if total > MAX_EXTRACTED_BYTES {
            return Err("Archive exceeds the extraction size limit".into());
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut out = File::create(&target).map_err(|e| e.to_string())?;
        // Trust the declared size only as a budget; read one extra byte to
        // detect an archive that lies about its uncompressed size.
        let written = io::copy(&mut entry.take(size.saturating_add(1)), &mut out)
            .map_err(|e| e.to_string())?;
        if written != size {
            return Err(format!("Truncated or oversized ZIP entry: {raw_name}"));
        }
        out.sync_all().ok();
    }
    Ok(total)
}

fn safe_extract_targz_generic(archive_path: &Path, dest: &Path) -> Result<u64, String> {
    let file = File::open(archive_path).map_err(|e| format!("Cannot open archive: {e}"))?;
    let decoder = GzDecoder::new(file);
    let mut archive = Archive::new(decoder);
    let mut count = 0u64;
    let mut total = 0u64;
    for entry in archive
        .entries()
        .map_err(|e| format!("Cannot read archive: {e}"))?
    {
        let entry = entry.map_err(|e| e.to_string())?;
        count += 1;
        if count > MAX_ENTRIES {
            return Err("Archive has too many entries".into());
        }
        let path = entry.path().map_err(|e| e.to_string())?.into_owned();
        validate_entry_path(&path)?;
        match entry.header().entry_type() {
            EntryType::Regular | EntryType::Continuous => {}
            EntryType::Directory => {
                fs::create_dir_all(dest.join(&path)).map_err(|e| e.to_string())?;
                continue;
            }
            _ => {
                return Err(format!(
                    "Archive contains a link or special file: {}",
                    path.display()
                ));
            }
        }
        let size = entry.header().size().map_err(|e| e.to_string())?;
        if size > MAX_FILE_BYTES {
            return Err(format!("File too large in archive: {}", path.display()));
        }
        total = total.saturating_add(size);
        if total > MAX_EXTRACTED_BYTES {
            return Err("Archive exceeds the extraction size limit".into());
        }
        let target = dest.join(&path);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut out = File::create(&target).map_err(|e| e.to_string())?;
        let written = io::copy(&mut entry.take(size.saturating_add(1)), &mut out)
            .map_err(|e| e.to_string())?;
        if written != size {
            return Err(format!("Truncated or oversized entry: {}", path.display()));
        }
        out.sync_all().ok();
    }
    Ok(total)
}

/// Extracts a launcher package `.tar.gz` into `dest`, rejecting traversal, absolute paths,
/// links, special files and oversized trees. Never executes entries.
pub fn safe_extract_targz(archive_path: &Path, dest: &Path) -> Result<ExtractedPackage, String> {
    let file = File::open(archive_path).map_err(|e| format!("Cannot open archive: {e}"))?;
    let decoder = GzDecoder::new(file);
    let mut archive = Archive::new(decoder);
    fs::create_dir_all(dest).map_err(|e| e.to_string())?;

    let mut entries = archive
        .entries()
        .map_err(|e| format!("Cannot read archive: {e}"))?;
    let mut count = 0u64;
    let mut total = 0u64;
    let mut package_json = None;
    let mut adapter_json = None;

    while let Some(entry) = entries.next().transpose().map_err(|e| e.to_string())? {
        count += 1;
        if count > MAX_ENTRIES {
            return Err("Archive has too many entries".into());
        }
        let path = entry.path().map_err(|e| e.to_string())?.into_owned();
        validate_entry_path(&path)?;
        let kind = entry.header().entry_type();
        match kind {
            EntryType::Regular | EntryType::Continuous => {}
            EntryType::Directory => {
                let target = dest.join(&path);
                fs::create_dir_all(&target).map_err(|e| e.to_string())?;
                continue;
            }
            _ => {
                return Err(format!(
                    "Archive contains a link or special file, which is not allowed: {}",
                    path.display()
                ));
            }
        }
        let size = entry.header().size().map_err(|e| e.to_string())?;
        if size > MAX_FILE_BYTES {
            return Err(format!("File too large in archive: {}", path.display()));
        }
        total = total.saturating_add(size);
        if total > MAX_EXTRACTED_BYTES {
            return Err("Archive exceeds the extraction size limit".into());
        }
        let target = dest.join(&path);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut limited = entry.take(size.saturating_add(1));
        let mut out = File::create(&target).map_err(|e| e.to_string())?;
        let written = io::copy(&mut limited, &mut out).map_err(|e| e.to_string())?;
        if written != size {
            return Err(format!("Truncated entry: {}", path.display()));
        }
        out.sync_all().ok();

        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if name == "vi-package.json" && package_json.is_none() {
            package_json = Some(target.clone());
        }
        if name == "adapter.json" && adapter_json.is_none() {
            adapter_json = Some(target.clone());
        }
    }

    let package_path = package_json.ok_or("Package is missing vi-package.json")?;
    let package: PackageManifest =
        crate::storage::json(&package_path).map_err(|e| format!("Invalid vi-package.json: {e}"))?;
    if package.id.is_empty() || package.version.is_empty() || package.adapter_id.is_empty() {
        return Err("Package manifest is missing id, version or adapterId".into());
    }
    let adapter_path = adapter_json.ok_or("Package is missing adapter.json")?;
    let mut adapter: Adapter =
        crate::storage::json(&adapter_path).map_err(|e| format!("Invalid adapter.json: {e}"))?;
    adapter.normalize();
    if adapter.id != package.adapter_id {
        return Err("Package adapterId does not match adapter.json id".into());
    }
    for required in [&adapter.wrapper, &adapter.binary] {
        if !dest.join(required).is_file() {
            return Err(format!("Package is missing declared file: {required}"));
        }
    }
    Ok(ExtractedPackage {
        id: package.id,
        version: package.version,
        adapter_id: package.adapter_id,
    })
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageManifest {
    pub id: String,
    pub version: String,
    pub adapter_id: String,
}

/// Declarative description of a real upstream archive layout, supplied by an
/// adapter or release hint. No scripts or code are executed.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpstreamLayout {
    /// Single top-level directory the upstream archive wraps its files in.
    #[serde(default)]
    pub strip_top_level: Option<String>,
    /// Files that must exist (relative to the content root) for install to succeed.
    #[serde(default)]
    pub required_files: Option<Vec<String>>,
    /// Asset name substrings that identify a FULL archive (vs an UPDATE patch).
    #[serde(default)]
    pub full_asset_markers: Vec<String>,
}

#[derive(Clone)]
pub struct ExtractedPackage {
    pub id: String,
    pub version: String,
    pub adapter_id: String,
}

/// A managed versioned installation store under the launcher data root.
pub struct ManagedStore {
    root: PathBuf,
}

impl ManagedStore {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            root: data_dir.join("runtimes"),
        }
    }

    fn id_dir(&self, id: &str) -> Result<PathBuf, String> {
        if !crate::storage::id(id) {
            return Err("Invalid runtime id".into());
        }
        Ok(self.root.join(id))
    }

    /// Installs a verified archive into its version directory. Existing
    /// versions and the active pointer are untouched until staging fully
    /// succeeds; a failed extraction leaves no partial version behind.
    pub fn install_archive(
        &self,
        archive: &Path,
        expected_digest: Option<&str>,
        provenance: Provenance,
    ) -> Result<InstalledVersion, String> {
        if let Some(expected) = expected_digest {
            let actual = hash_file(archive).map_err(|e| e.to_string())?;
            if !verify_digest(&actual, expected) {
                return Err(
                    "Downloaded archive checksum did not match; installation aborted".into(),
                );
            }
        }
        // Peek the manifest to learn id/version before choosing the final dir.
        let staging_root = self.root.join(".stage");
        let _ = fs::remove_dir_all(&staging_root);
        fs::create_dir_all(&staging_root).map_err(|e| e.to_string())?;
        let stage = tempfile::Builder::new()
            .prefix("pkg-")
            .tempdir_in(&staging_root)
            .map_err(|e| e.to_string())?;
        let extracted = safe_extract_targz(archive, stage.path())?;

        let id_dir = self.id_dir(&extracted.id)?;
        let version_dir = id_dir.join(safe_version(&extracted.version)?);
        if version_dir.exists() {
            return Err(format!(
                "Version {} is already installed",
                extracted.version
            ));
        }
        fs::create_dir_all(&id_dir).map_err(|e| e.to_string())?;
        // Persist provenance next to the version before the atomic rename.
        let provenance_path = stage.path().join("install-provenance.json");
        fs::write(
            &provenance_path,
            serde_json::to_vec_pretty(&ProvenanceRecord {
                provenance,
                digest: expected_digest.map(str::to_owned),
                installed_at: crate::storage::now(),
            })
            .map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        fs::rename(stage.path(), &version_dir).map_err(|e| e.to_string())?;
        let _ = fs::remove_dir_all(&staging_root);
        Ok(InstalledVersion {
            id: extracted.id,
            version: extracted.version,
            path: version_dir,
            adapter_id: extracted.adapter_id,
        })
    }

    /// Installs a real upstream archive (ZIP or TAR.GZ) that has no launcher
    /// package manifest. `id` is the runtime id, `version` the release tag, and
    /// `layout` optionally names the single top-level directory the upstream
    /// archive wraps its files in (which is flattened). Existing versions and
    /// saves are untouched; a failed extraction removes only the staging dir.
    pub fn install_upstream_archive(
        &self,
        archive: &Path,
        id: &str,
        version: &str,
        expected_digest: Option<&str>,
        provenance: Provenance,
        layout: Option<&UpstreamLayout>,
    ) -> Result<InstalledVersion, String> {
        if let Some(expected) = expected_digest {
            let actual = hash_file(archive).map_err(|e| e.to_string())?;
            if !verify_digest(&actual, expected) {
                return Err(
                    "Downloaded archive checksum did not match; installation aborted".into(),
                );
            }
        }
        let version = safe_version(version)?;
        let id_dir = self.id_dir(id)?;
        let version_dir = id_dir.join(&version);
        if version_dir.exists() {
            return Err(format!("Version {version} is already installed"));
        }

        let staging_root = self.root.join(".stage");
        let _ = fs::remove_dir_all(&staging_root);
        fs::create_dir_all(&staging_root).map_err(|e| e.to_string())?;
        let stage = tempfile::Builder::new()
            .prefix("up-")
            .tempdir_in(&staging_root)
            .map_err(|e| e.to_string())?;

        safe_extract_generic(archive, stage.path())?;

        // Upstream FULL/UPDATE archives commonly wrap everything in one folder.
        // Flatten a declared wrapper, or auto-flatten when extraction produced
        // exactly one top-level directory and no loose root files.
        let mut content_root = stage.path().to_path_buf();
        let declared_wrapper = layout.and_then(|l| l.strip_top_level.as_ref());
        if let Some(wrapper) = declared_wrapper {
            let wrapped = stage.path().join(wrapper);
            if wrapped.is_dir() {
                content_root = wrapped;
            }
        } else if let Ok(entries) = fs::read_dir(stage.path()) {
            let items: Vec<_> = entries.flatten().collect();
            if items.len() == 1 && items[0].file_type().is_ok_and(|t| t.is_dir()) {
                content_root = items[0].path();
            }
        }

        // Declarative required files, relative to the (possibly flattened) root.
        if let Some(required) = layout.and_then(|l| l.required_files.as_ref()) {
            for file in required {
                let relative = validate_entry_path(Path::new(file))?;
                if !content_root.join(&relative).is_file() {
                    return Err(format!("Upstream archive is missing expected file: {file}"));
                }
            }
        }

        fs::create_dir_all(&id_dir).map_err(|e| e.to_string())?;
        let provenance_path = content_root.join("install-provenance.json");
        fs::write(
            &provenance_path,
            serde_json::to_vec_pretty(&ProvenanceRecord {
                provenance,
                digest: expected_digest.map(str::to_owned),
                installed_at: crate::storage::now(),
            })
            .map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;

        // Move the content root into place. If it is the stage root itself,
        // rename the whole temp dir; otherwise move the flattened subtree.
        if content_root == stage.path() {
            fs::rename(stage.path(), &version_dir).map_err(|e| e.to_string())?;
        } else {
            fs::rename(&content_root, &version_dir).map_err(|e| e.to_string())?;
        }
        let _ = fs::remove_dir_all(&staging_root);

        Ok(InstalledVersion {
            id: id.to_owned(),
            version,
            path: version_dir,
            adapter_id: String::new(),
        })
    }

    pub fn list_versions(&self, id: &str) -> Vec<InstalledVersion> {
        let Ok(dir) = self.id_dir(id) else {
            return vec![];
        };
        let Ok(entries) = fs::read_dir(&dir) else {
            return vec![];
        };
        entries
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .map(|e| {
                let path = e.path();
                let version = e.file_name().to_string_lossy().into_owned();
                InstalledVersion {
                    id: id.to_owned(),
                    version,
                    path,
                    adapter_id: String::new(),
                }
            })
            .collect()
    }

    /// Removes a managed version directory. Refuses external roots and the
    /// currently active version. Saves live outside the version directory and
    /// are never touched.
    pub fn remove_version(
        &self,
        id: &str,
        version: &str,
        active_version: Option<&str>,
    ) -> Result<u64, String> {
        if active_version == Some(version) {
            return Err("Switch to another version before removing the active one".into());
        }
        let dir = self.id_dir(id)?.join(safe_version(version)?);
        let canonical_root = fs::canonicalize(&self.root).map_err(|e| e.to_string())?;
        let canonical_dir = fs::canonicalize(&dir).map_err(|e| e.to_string())?;
        if !canonical_dir.starts_with(&canonical_root) {
            return Err("Refusing to remove a path outside the managed store".into());
        }
        if !dir.is_dir() {
            return Err("That managed version does not exist".into());
        }
        let bytes = dir_size(&dir);
        fs::remove_dir_all(&dir).map_err(|e| e.to_string())?;
        Ok(bytes)
    }

    pub fn disk_usage(&self) -> u64 {
        dir_size(&self.root)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProvenanceRecord {
    provenance: Provenance,
    digest: Option<String>,
    installed_at: u64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledVersion {
    pub id: String,
    pub version: String,
    pub path: PathBuf,
    pub adapter_id: String,
}

fn safe_version(version: &str) -> Result<String, String> {
    let trimmed = version.trim();
    if trimmed.is_empty()
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+'))
    {
        return Err("Invalid version string".into());
    }
    Ok(trimmed.to_owned())
}

fn dir_size(path: &Path) -> u64 {
    let mut total = 0u64;
    let mut pending = vec![path.to_path_buf()];
    while let Some(current) = pending.pop() {
        if let Ok(metadata) = fs::symlink_metadata(&current) {
            use std::os::unix::fs::MetadataExt;
            total = total.saturating_add(metadata.blocks() * 512);
            if metadata.is_dir()
                && let Ok(entries) = fs::read_dir(&current)
            {
                for entry in entries.flatten() {
                    pending.push(entry.path());
                }
            }
        }
    }
    total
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
    let dest = dest_dir.join(format!("{}.download", safe_version(&asset.name)?));
    let result = curl(tools, &asset.url, MAX_ARCHIVE_BYTES, Some(&dest));
    if let Err(error) = result {
        let _ = fs::remove_file(&dest);
        return Err(error);
    }
    Ok(dest)
}

/// Fetches an upstream checksum file when the release publishes one.
pub fn fetch_checksum(tools: &Tools, url: &str) -> Result<Option<String>, String> {
    let bytes = curl(tools, url, 1024 * 1024, None)?;
    let text = String::from_utf8_lossy(&bytes);
    // Accept either "<hex>  filename" or a bare hex digest.
    let token = text
        .split_whitespace()
        .find(|word| word.len() >= 32 && word.chars().all(|c| c.is_ascii_hexdigit()));
    Ok(token.map(str::to_owned))
}

/// Current active-version pointer schema. Files without a version are schema 1.
pub const ACTIVE_VERSIONS_VERSION: u32 = 2;

/// In-memory active-version pointer per runtime, persisted as JSON. This is
/// the lifecycle view of activation; the registry remains the source of truth
/// for discovered roots and trust.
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

    pub fn activate(&mut self, id: &str, version: &str) {
        if let Some(current) = self.active.get(id)
            && current != version
        {
            self.previous.insert(id.to_owned(), current.clone());
        }
        self.active.insert(id.to_owned(), version.to_owned());
    }

    pub fn rollback(&mut self, id: &str) -> Option<String> {
        let previous = self.previous.remove(id)?;
        if let Some(current) = self.active.get(id).cloned() {
            self.previous.insert(id.to_owned(), current);
        }
        self.active.insert(id.to_owned(), previous.clone());
        Some(previous)
    }

    pub fn save(&mut self, path: &Path) -> Result<(), String> {
        self.version = ACTIVE_VERSIONS_VERSION;
        if let Some(parent) = path.parent() {
            crate::storage::private_dir(parent).map_err(|e| e.to_string())?;
        }
        crate::storage::write_json(path, self).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    use flate2::Compression;
    use flate2::write::GzEncoder;
    use std::io::Write;

    fn adapter_json() -> serde_json::Value {
        serde_json::json!({
            "version": 2, "id": "fixture-runtime", "family": "Cnf", "name": "Fixture",
            "revision": "1.0", "provenance": "test", "wrapper": "wrap.sh", "wrapperHash": "",
            "binary": "game.exe", "binaryHash": "", "cacheRoot": "cache",
            "cacheCompatibility": "test", "profile": "fixture", "savePath": "saves",
            "modes": [{"id":"default","output":"1920x1080","internal":"1280x720","upscaler":"none","quality":"Fixed","frameGeneration":"Off"}],
            "presets": {"Balanced": "default"}, "options": [], "marker": null, "rayTracing": null,
            "shaderSet": null, "recording": null, "benchmark": null, "shaderPreparation": null,
            "updateReview": null, "requires": []
        })
    }

    fn build_archive(dir: &Path, entries: &[(&str, &[u8])]) -> PathBuf {
        let tar_gz = dir.join("pkg.tar.gz");
        let file = File::create(&tar_gz).unwrap();
        let encoder = GzEncoder::new(file, Compression::fast());
        let mut builder = tar::Builder::new(encoder);
        for (name, data) in entries {
            let mut header = tar::Header::new_gnu();
            header.set_size(data.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            builder.append_data(&mut header, name, *data).unwrap();
        }
        builder.finish().unwrap();
        tar_gz
    }

    fn valid_entries() -> Vec<(&'static str, &'static [u8])> {
        let package =
            br#"{"id":"fixture-runtime","version":"1.0.0","adapterId":"fixture-runtime"}"#;
        let adapter = serde_json::to_vec(&adapter_json()).unwrap();
        let adapter_leaked: &'static [u8] = Box::leak(adapter.into_boxed_slice());
        vec![
            ("vi-package.json", package),
            ("adapter.json", adapter_leaked),
            ("wrap.sh", b"#!/bin/sh\nexit 0\n"),
            ("game.exe", b"MZ fixture"),
        ]
    }

    #[test]
    fn traversal_and_absolute_paths_are_rejected() {
        assert!(validate_entry_path(Path::new("../escape.txt")).is_err());
        assert!(validate_entry_path(Path::new("/etc/passwd")).is_err());
        assert!(validate_entry_path(Path::new("safe/file.txt")).is_ok());
        assert!(validate_entry_path(Path::new("sub/../../escape.txt")).is_err());
    }

    #[test]
    fn install_is_atomic_and_versions_coexist_with_saves_untouched() {
        let temp = tempfile::tempdir().unwrap();
        let store = ManagedStore::new(&temp.path().join("data"));
        let archive = build_archive(temp.path(), &valid_entries());

        let first = store
            .install_archive(&archive, None, Provenance::LocallyRecorded)
            .unwrap();
        assert_eq!(first.version, "1.0.0");
        assert!(first.path.join("game.exe").is_file());

        // A save living outside the version directory (external runtime root)
        // is never touched by install, rollback or removal.
        let external_root = temp.path().join("Games/fixture");
        let save = external_root.join("saves/profile/save.dat");
        fs::create_dir_all(save.parent().unwrap()).unwrap();
        fs::write(&save, b"progress").unwrap();

        // Same version cannot be installed twice.
        assert!(
            store
                .install_archive(&archive, None, Provenance::LocallyRecorded)
                .is_err()
        );

        // A new version installs alongside the old one.
        let mut v2_entries = valid_entries();
        let package_v2 =
            br#"{"id":"fixture-runtime","version":"2.0.0","adapterId":"fixture-runtime"}"#;
        v2_entries[0] = ("vi-package.json", package_v2);
        let archive2 = build_archive(temp.path(), &v2_entries);
        let second = store
            .install_archive(&archive2, None, Provenance::UpstreamVerified)
            .unwrap();
        assert_eq!(second.version, "2.0.0");
        let versions = store.list_versions("fixture-runtime");
        assert_eq!(versions.len(), 2);

        // Active pointer activation and rollback. v1 is active first, then v2.
        let pointers_path = temp.path().join("data/active.json");
        let mut pointers = ActivePointers::default();
        pointers.activate("fixture-runtime", "1.0.0");
        pointers.activate("fixture-runtime", "2.0.0");
        pointers.save(&pointers_path).unwrap();
        assert_eq!(pointers.active["fixture-runtime"], "2.0.0");
        let previous = pointers.rollback("fixture-runtime").unwrap();
        assert_eq!(previous, "1.0.0");
        pointers.save(&pointers_path).unwrap();

        // Cannot remove the active version.
        assert!(
            store
                .remove_version("fixture-runtime", "1.0.0", Some("1.0.0"))
                .is_err()
        );
        // Removing a non-active managed version deletes only that dir.
        let removed = store
            .remove_version("fixture-runtime", "2.0.0", Some("1.0.0"))
            .unwrap();
        assert!(removed > 0);
        assert!(!second.path.exists());
        assert!(first.path.exists());
        // External save survived everything.
        assert_eq!(fs::read(&save).unwrap(), b"progress");
    }

    #[test]
    fn active_version_pointers_are_versioned_and_never_silently_reset() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("active-versions.json");
        fs::write(&path, r#"{"active":{},"previous":{},"future":true}"#).unwrap();
        let mut pointers = ActivePointers::load(&path).unwrap();
        assert_eq!(pointers.version, 1);
        assert_eq!(pointers.extra["future"], serde_json::json!(true));
        pointers.activate("fixture-runtime", "1.0.0");
        pointers.save(&path).unwrap();
        let saved: serde_json::Value = crate::storage::json(&path).unwrap();
        assert_eq!(saved["version"], serde_json::json!(ACTIVE_VERSIONS_VERSION));
        assert_eq!(saved["future"], serde_json::json!(true));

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
    fn checksum_mismatch_aborts_before_extraction() {
        let temp = tempfile::tempdir().unwrap();
        let store = ManagedStore::new(&temp.path().join("data"));
        let archive = build_archive(temp.path(), &valid_entries());
        let result = store.install_archive(
            &archive,
            Some(&"0".repeat(64)),
            Provenance::UpstreamVerified,
        );
        assert!(result.is_err());
        assert!(!temp.path().join("data/runtimes").exists());
    }

    #[test]
    fn provenance_classification_prefers_upstream_then_pin_then_local() {
        let actual = "abc";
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

    #[test]
    fn unsafe_versions_are_rejected() {
        assert!(safe_version("1.0.0").is_ok());
        assert!(safe_version("../etc").is_err());
        assert!(safe_version("a/b").is_err());
    }

    fn build_zip(dir: &Path, entries: &[(&str, &[u8])]) -> PathBuf {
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

    #[test]
    fn generic_zip_extraction_flattens_single_wrapper_dir() {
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

        let store = ManagedStore::new(&temp.path().join("data"));
        let installed = store
            .install_upstream_archive(
                &zip,
                "cnf-v124-amd",
                "v1.3.0",
                None,
                Provenance::LocallyRecorded,
                None,
            )
            .unwrap();
        // Auto-flatten moved the single wrapper dir to the version root.
        assert!(installed.path.join("game.exe").is_file());
        assert!(installed.path.join("wrap.sh").is_file());
        assert_eq!(installed.version, "v1.3.0");
    }

    #[test]
    fn generic_install_rejects_traversal_zip_entries() {
        let temp = tempfile::tempdir().unwrap();
        let zip = build_zip(temp.path(), &[("../escape.txt", b"x")]);
        let dest = temp.path().join("out");
        assert!(safe_extract_generic(&zip, &dest).is_err());
        assert!(!temp.path().join("escape.txt").exists());
    }

    #[test]
    fn generic_install_checksum_mismatch_aborts() {
        let temp = tempfile::tempdir().unwrap();
        let zip = build_zip(temp.path(), &[("app/game.exe", b"MZ")]);
        let store = ManagedStore::new(&temp.path().join("data"));
        let result = store.install_upstream_archive(
            &zip,
            "id",
            "v1",
            Some(&"0".repeat(64)),
            Provenance::UpstreamVerified,
            None,
        );
        assert!(result.is_err());
        assert!(!temp.path().join("data/runtimes").exists());
    }
}

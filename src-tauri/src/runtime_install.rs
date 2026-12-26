//! One-click installation of community runtimes.
//!
//! Which projects can be installed comes from the runtime list
//! ([`crate::runtime_list`]); this module implements every way a package can
//! be fetched, checked and started. An install always takes the project's
//! newest release:
//!
//! 1. The release is read from the GitHub API. The tag and asset names are
//!    validated, and the download link is built from them, never taken from the
//!    response.
//! 2. The asset is downloaded over HTTPS only and must match the SHA-256 GitHub
//!    records for it. A release without a recorded digest is refused.
//! 3. Archives are unpacked with [`crate::archive`] into a staging folder;
//!    nothing in them runs during the install.
//! 4. The package replaces `app/` in `<data>/runtimes/<id>`. `state/` (prefix,
//!    saves and caches) is kept across updates.
//! 5. A wrapper (`vi-launch.sh`) and a descriptor (`vi-runtime.json`) are
//!    written beside it, and the folder is imported like any user runtime.
//!
//! Nobody reviewed these runtimes. They are user-supplied runtimes in every
//! respect: the first Play asks to accept the executable digest, and the user
//! is told to make sure the project is safe before installing it.

use crate::archive::{self, Format, Policy};
use crate::cancel::CancelToken;
use crate::gpu::Card;
use crate::launcher_update::Version;
use crate::needs::Missing;
use crate::runtime_kept;
use crate::runtime_list::{self, Entry, Kind, List, Source, safe_name};
use crate::runtime_source;
use crate::staging::StagingArea;
use crate::storage;
use crate::tools::Tools;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Mutex;
use std::time::Duration;

/// Folder below the launcher data folder that holds installed runtimes.
pub const RUNTIMES: &str = "runtimes";
/// Generated launch wrapper, relative to the installation.
pub const WRAPPER: &str = "vi-launch.sh";
/// Generated descriptor, relative to the installation.
pub const DESCRIPTOR: &str = "vi-runtime.json";
/// Record of the installed release, relative to the installation.
pub(crate) const RECORD: &str = "vi-install.json";
/// Every generated descriptor's provenance starts with this, in the words of
/// the name before Pierhead, so older descriptors and launchers still match, which is how a
/// later install recognises a descriptor it may replace.
pub const PROVENANCE: &str = "Installed by VI Launcher from ";
/// The provenance prefix of a runtime Pierhead built from source.
pub const BUILT: &str = "Built by VI Launcher from ";

/// True for a descriptor provenance that an install or build of this
/// launcher wrote.
pub fn ours(provenance: &str) -> bool {
    provenance.starts_with(PROVENANCE) || provenance.starts_with(BUILT)
}
/// The largest release asset the launcher downloads.
const MAX_ASSET: u64 = 2 * 1024 * 1024 * 1024;
/// The environment variable that carries the console profile option.
const CONSOLE_ENV: &str = "RUNTIME_CONSOLE";

/// True for a link the launcher may hand to the browser: an `https` URL with
/// a host, no credentials and only printable ASCII. Runtime project and
/// release pages are opened this way.
pub fn is_web_link(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    url.len() <= 2048
        && !host.is_empty()
        && !host.contains('@')
        && url.bytes().all(|byte| {
            byte.is_ascii_graphic() && !matches!(byte, b'"' | b'\\' | b'`' | b'<' | b'>')
        })
}

/// The release an install takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub tag: String,
    /// The package's file name (for a split archive, the joined name).
    pub asset: String,
    pub size: u64,
    pub sha256: String,
    /// GitHub's update time, which tells a rolling release's versions apart.
    pub updated: String,
    /// The files downloaded and joined into `asset`, in order, with their
    /// sizes. Empty means `asset` itself.
    pub parts: Vec<(String, u64)>,
    /// Set when this release is built from source rather than downloaded.
    pub built: Option<Built>,
    /// Why the package cannot be traced to its tag, when its build-info.json
    /// says so (see `check_source`).
    pub source_warning: Option<String>,
    /// Which added files (VODKA's FSR) could not be fetched for this
    /// install, when one could not.
    pub extras_warning: Option<String>,
}

/// The source a runtime was built from.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Built {
    /// The tag or branch, e.g. `v0.7.6` or `release/linux-v1.3.1`.
    pub git_ref: String,
    /// The commit built, 40 lowercase hex digits.
    pub commit: String,
}

impl Release {
    fn files(&self) -> Vec<(String, u64)> {
        if self.parts.is_empty() {
            vec![(self.asset.clone(), self.size)]
        } else {
            self.parts.clone()
        }
    }
}

/// What `vi-install.json` records about the installed release.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Installed {
    pub tag: String,
    pub asset: String,
    pub sha256: String,
    #[serde(default)]
    pub updated: String,
    pub installed_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub built: Option<Built>,
    /// Why the installed package cannot be traced to its tag, if it cannot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_warning: Option<String>,
    /// Files the launcher adds to the package (VODKA's FSR) that the last
    /// install or update could not fetch, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extras_warning: Option<String>,
    /// The list entry this copy was installed from. It writes the copy's
    /// launch files, whatever the list says later. Installs before 0.10 have
    /// none.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "runtime_list::recorded"
    )]
    pub entry: Option<Entry>,
}

/// A runtime as the Runtimes page shows it.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogView {
    pub id: String,
    pub name: String,
    pub url: String,
    pub summary: String,
    pub note: Option<String>,
    pub installed: Option<Installed>,
    /// What building it takes, when it can be built.
    pub build_cost: Option<String>,
    /// A build left files that can be removed.
    pub build_files: bool,
    /// Installing it means building it, which takes this long and this much
    /// space. It keeps its saves outside the launcher's folders.
    pub cost: Option<String>,
    /// Something of an install is left to delete, even without a complete
    /// install record.
    pub present: bool,
    /// Why it can no longer be installed, updated or built.
    pub retired: Option<String>,
    /// Why its host does not offer the project any more. Trying again is
    /// possible, unlike for a retired one.
    pub unavailable: Option<String>,
    /// The project page the installed copy came from, when the list now names
    /// another one. Updating needs the user's trust in the new project.
    pub moved_from: Option<String>,
    /// What this computer lacks to run it, as far as the launcher can tell.
    pub unmet: Vec<String>,
    /// What installing or updating it brings along.
    pub missing: Option<Missing>,
    /// What building it brings along.
    pub build_missing: Option<Missing>,
    /// Why this is the one to take on this computer, for one runtime at most.
    pub recommended: Option<String>,
    /// The version it can go back to.
    pub previous: Option<String>,
    /// The user keeps it on its version.
    pub stays: bool,
    /// The versions after the installed one that the last look found, the newest
    /// first. An update takes that one.
    pub newer: Vec<Published>,
}

pub fn root(data: &Path, id: &str) -> PathBuf {
    data.join(RUNTIMES).join(id)
}

/// The folder for the source and the files of a build.
pub fn build_folder(data: &Path, id: &str) -> PathBuf {
    root(data, id).join("build")
}

pub fn has_build_files(data: &Path, id: &str) -> bool {
    build_folder(data, id).is_dir()
}

pub fn installed(data: &Path, id: &str) -> Option<Installed> {
    storage::json(&root(data, id).join(RECORD)).ok()
}

/// Deletes an install folder: the package, its saves, settings, Proton prefix,
/// caches and logs. A missing folder is not an error. Never follows links.
pub fn remove(data: &Path, id: &str) -> Result<(), String> {
    let root = root(data, id);
    match fs::symlink_metadata(&root) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.to_string()),
        Ok(metadata) if !metadata.is_dir() => Err(format!(
            "{} is not a folder. Nothing was deleted.",
            root.display()
        )),
        Ok(_) => crate::staging::remove_tree(&root)
            .map_err(|error| format!("Could not delete {}: {error}", root.display())),
    }
}

/// The entry an installed copy was installed from. Copies from before the
/// launcher recorded it fall back to the embedded entry of the same project.
pub fn installed_entry(data: &Path, id: &str) -> Option<Entry> {
    installed(data, id)?.entry.or_else(|| {
        let project = project(data, id)?;
        runtime_list::built_in()
            .entry(id)
            .filter(|entry| entry.web() == project)
            .cloned()
    })
}

/// The page of the project an installed copy came from.
pub fn project(data: &Path, id: &str) -> Option<String> {
    let recorded = installed(data, id).and_then(|installed| installed.entry);
    recorded.map(|entry| entry.web()).or_else(|| {
        let descriptor: Value = storage::json(&root(data, id).join(DESCRIPTOR)).ok()?;
        descriptor["upstream"].as_str().map(str::to_owned)
    })
}

/// Refuses to install, update or build unless the user agreed to exactly this
/// project: `seen` is the page they were shown, and `trusted` says that they
/// confirmed the safety warning for it. A copy that already came from the
/// project needs no second confirmation.
pub fn consent(data: &Path, entry: &Entry, seen: &str, trusted: bool) -> Result<(), String> {
    let known = project(data, &entry.id) == Some(entry.web());
    consent_to(entry, seen, trusted || known)
}

/// [`consent`] when the caller knows whether the project is trusted.
pub fn consent_to(entry: &Entry, seen: &str, trusted: bool) -> Result<(), String> {
    let page = entry.web();
    if seen != page {
        return Err(format!(
            "The runtime list changed: {} now comes from {page}. Look at that page and try again. Nothing was installed.",
            entry.name
        ));
    }
    if !trusted {
        return Err(format!(
            "Confirm that you trust {page} first. Nothing was installed."
        ));
    }
    Ok(())
}

/// The runtimes to show: those on offer, and every installed copy, whether
/// the list still offers it or not.
pub fn catalog(data: &Path, list: &List, card: Option<Card>) -> Vec<CatalogView> {
    catalog_with(data, list, card, None)
}

/// [`catalog`] with the PengVIn the launcher uses, which is not in an install
/// folder of the launcher.
pub fn catalog_with(
    data: &Path,
    list: &List,
    card: Option<Card>,
    pengvin: Option<Installed>,
) -> Vec<CatalogView> {
    let view = |entry: &Entry| {
        let url = entry.web();
        let own = entry.kind == Kind::Pengvin;
        let pengvin = pengvin.clone().filter(|_| own);
        let pengvin_here = pengvin.is_some();
        CatalogView {
            id: entry.id.clone(),
            name: entry.name.clone(),
            summary: entry.summary.clone(),
            note: entry.note.clone(),
            present: pengvin_here || fs::symlink_metadata(root(data, &entry.id)).is_ok(),
            installed: pengvin.or_else(|| installed(data, &entry.id)),
            cost: own.then(crate::pengvin_build::cost),
            build_cost: entry
                .build()
                .filter(|_| entry.retired.is_none())
                .map(crate::runtime_build::cost),
            build_files: pengvin_here || has_build_files(data, &entry.id),
            retired: entry.retired.clone(),
            unavailable: runtime_source::reason(data, entry),
            moved_from: project(data, &entry.id).filter(|project| *project != url),
            unmet: entry.needs.unmet(card, runtime_list::cpu_has),
            missing: None,
            build_missing: None,
            recommended: None,
            previous: None,
            stays: false,
            newer: vec![],
            url,
        }
    };
    let mut views: Vec<CatalogView> = list
        .entries
        .iter()
        .map(view)
        .filter(|view| view.retired.is_none() || view.present)
        .collect();
    let mut unlisted = unlisted(data, list);
    if pengvin.is_some() && list.entry(crate::pengvin::ID).is_none() {
        unlisted.push(crate::pengvin::ID.into());
    }
    for id in unlisted {
        let entry = installed_entry(data, &id);
        views.push(CatalogView {
            name: entry
                .as_ref()
                .map_or_else(|| id.clone(), |entry| entry.name.clone()),
            url: project(data, &id).unwrap_or_default(),
            summary: String::new(),
            note: None,
            installed: installed(data, &id)
                .or_else(|| pengvin.clone().filter(|_| id == crate::pengvin::ID)),
            build_cost: None,
            build_files: has_build_files(data, &id) || id == crate::pengvin::ID,
            cost: None,
            present: true,
            retired: Some(UNLISTED.into()),
            unavailable: None,
            moved_from: None,
            unmet: vec![],
            missing: None,
            build_missing: None,
            recommended: None,
            previous: None,
            stays: false,
            newer: vec![],
            id,
        });
    }
    views
}

/// Marks the runtime to take on this computer and puts it first. One whose host
/// does not offer it is left out, and so is one that needs packages this system
/// does not take.
pub fn recommend(views: &mut [CatalogView], list: &List, card: Option<Card>) {
    let possible = |missing: &Missing| missing.packages.is_empty() || missing.command.is_some();
    let offered = |entry: &&Entry| {
        views.iter().any(|view| {
            view.id == entry.id
                && view.unavailable.is_none()
                && view.missing.as_ref().is_none_or(possible)
        })
    };
    let entries = list.entries.iter().filter(offered);
    let Some((entry, why)) = runtime_list::recommended(entries, card, runtime_list::cpu_has) else {
        return;
    };
    if let Some(at) = views.iter().position(|view| view.id == entry.id) {
        views[at].recommended = Some(why);
        views[..=at].rotate_right(1);
    }
}

const UNLISTED: &str = "It is no longer in the runtime list, so there are no more updates here. An installed copy keeps working.";

/// Installed copies the list does not name.
fn unlisted(data: &Path, list: &List) -> Vec<String> {
    let mut ids: Vec<String> = installed_ids(data)
        .into_iter()
        .filter(|id| list.entry(id).is_none())
        .collect();
    ids.sort();
    ids
}

/// Every runtime with an install folder, also one that is a link to another
/// disk.
pub fn installed_ids(data: &Path) -> Vec<String> {
    fs::read_dir(data.join(RUNTIMES))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|item| item.path().is_dir())
        .filter_map(|item| item.file_name().into_string().ok())
        .filter(|name| storage::id(name))
        .collect()
}

/// The install in progress, for the progress bar. One install runs at a time.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub id: String,
    pub phase: String,
    pub received: u64,
    pub total: u64,
}

static PROGRESS: Mutex<Option<Progress>> = Mutex::new(None);

pub fn progress() -> Option<Progress> {
    PROGRESS.lock().ok().and_then(|progress| progress.clone())
}

/// Updates the progress of the install that holds the slot for `id`.
pub(crate) fn report(id: &str, phase: &str, received: u64, total: u64) {
    if let Ok(mut progress) = PROGRESS.lock()
        && let Some(current) = progress.as_mut()
        && current.id == id
    {
        current.phase = phase.into();
        current.received = received;
        current.total = total;
    }
}

/// The cancel token of the install that holds the slot.
static CANCEL: Mutex<Option<CancelToken>> = Mutex::new(None);

/// Cancels the install in progress, if any.
pub fn cancel_install() {
    if let Ok(cancel) = CANCEL.lock()
        && let Some(token) = cancel.as_ref()
    {
        token.cancel();
    }
}

/// The cancel token of the install in progress (a fresh one when none is).
pub fn install_token() -> CancelToken {
    CANCEL
        .lock()
        .ok()
        .and_then(|cancel| cancel.clone())
        .unwrap_or_default()
}

/// Claims the single install slot until dropped.
#[derive(Debug)]
pub struct Slot;

impl Slot {
    pub fn claim(id: &str) -> Result<Self, String> {
        let mut progress = PROGRESS
            .lock()
            .map_err(|_| "Install state unavailable".to_owned())?;
        if let Some(current) = progress.as_ref() {
            return Err(format!(
                "{} is being installed. Wait until it finishes.",
                current.id
            ));
        }
        *progress = Some(Progress {
            id: id.into(),
            phase: "Checking the newest release".into(),
            received: 0,
            total: 0,
        });
        if let Ok(mut cancel) = CANCEL.lock() {
            *cancel = Some(CancelToken::new());
        }
        Ok(Self)
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        if let Ok(mut cancel) = CANCEL.lock() {
            *cancel = None;
        }
        if let Ok(mut progress) = PROGRESS.lock() {
            *progress = None;
        }
    }
}

pub(crate) fn api_url(entry: &Entry) -> String {
    match (entry.source, entry.tag.as_deref()) {
        (Source::GitHub, Some(tag)) => format!("{}/releases/tags/{tag}", entry.api()),
        (Source::GitHub, None) => format!("{}/releases/latest", entry.api()),
        // Gitea lists releases newest first; its "latest" may be a release
        // of the project's own launcher, so the runtime's is picked from
        // the list (`parse_gitea`).
        _ => format!("{}/releases?limit=30", entry.api()),
    }
}

/// The download link of one release file, built from validated names only.
fn file_url(entry: &Entry, tag: &str, name: &str) -> String {
    format!("{}/releases/download/{tag}/{name}", entry.web())
}

/// The download link of the package, built from validated names only.
#[cfg(test)]
pub fn download_url(entry: &Entry, release: &Release) -> String {
    file_url(entry, &release.tag, &release.asset)
}

/// Reads one release from the GitHub API response.
fn parse_release(entry: &Entry, body: &[u8]) -> Result<Release, String> {
    let value: Value = serde_json::from_slice(body)
        .map_err(|_| format!("GitHub returned an unreadable release for {}", entry.name))?;
    github_release(entry, &value)
}

fn github_release(entry: &Entry, value: &Value) -> Result<Release, String> {
    if value["draft"].as_bool() == Some(true) {
        return Err(format!("The {} release is a draft", entry.name));
    }
    let tag = value["tag_name"].as_str().unwrap_or_default();
    if !safe_name(tag) || entry.tag.as_deref().is_some_and(|expected| expected != tag) {
        return Err(format!("The {} release has an unexpected tag", entry.name));
    }
    let assets = value["assets"].as_array().cloned().unwrap_or_default();
    let mut matching = assets.iter().filter(|asset| {
        asset["name"]
            .as_str()
            .is_some_and(|name| entry.asset.matches(name))
    });
    let asset = matching.next().ok_or_else(|| {
        format!(
            "The {} release {tag} has no package for Linux that Pierhead knows",
            entry.name
        )
    })?;
    if matching.next().is_some() {
        return Err(format!(
            "The {} release {tag} has more than one matching package",
            entry.name
        ));
    }
    let name = asset["name"].as_str().unwrap_or_default();
    if !safe_name(name) {
        return Err(format!(
            "The {} package has an unexpected file name",
            entry.name
        ));
    }
    let size = asset["size"].as_u64().unwrap_or(0);
    if size == 0 || size > MAX_ASSET {
        return Err(format!(
            "The {} package is empty or larger than 2 GiB",
            entry.name
        ));
    }
    let sha256 = asset["digest"]
        .as_str()
        .and_then(|digest| digest.strip_prefix("sha256:"))
        .filter(|hex| hex.len() == 64 && hex.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .map(str::to_ascii_lowercase)
        .ok_or_else(|| {
            format!(
                "GitHub has no SHA-256 for the {} package, so it cannot be verified. Nothing was installed.",
                entry.name
            )
        })?;
    Ok(Release {
        tag: tag.into(),
        asset: name.into(),
        size,
        sha256,
        updated: asset["updated_at"].as_str().unwrap_or_default().into(),
        parts: vec![],
        built: None,
        source_warning: None,
        extras_warning: None,
    })
}

/// The project's checksum file a release on a Gitea forge must carry.
const SUMS: &str = "SHA256SUMS.txt";

/// Whether an entry of a Gitea release list is a runtime release that was
/// published: a version tag (`v2.4.0`, not the project's `launcher-v1.7.3`) and
/// not a draft.
fn is_runtime_release(release: &Value) -> bool {
    release["draft"].as_bool() != Some(true)
        && release["tag_name"].as_str().is_some_and(|tag| {
            let mut chars = tag.chars();
            chars.next() == Some('v') && chars.next().is_some_and(|c| c.is_ascii_digit())
        })
}

/// Whether both tags are numbers and the first one is lower.
pub(crate) fn is_older(tag: &str, than: &str) -> bool {
    Version::of_tag(tag)
        .zip(Version::of_tag(than))
        .is_some_and(|(tag, than)| tag < than)
}

fn release_list(entry: &Entry, body: &[u8]) -> Result<Vec<Value>, String> {
    let value: Value = serde_json::from_slice(body).map_err(|_| {
        format!(
            "{} returned an unreadable release list for {}",
            entry.host_name(),
            entry.name
        )
    })?;
    Ok(value.as_array().cloned().unwrap_or_default())
}

/// Picks the newest final runtime release from a Gitea release list, which has
/// the newest first. `have` is the installed one: a pre-release is not replaced
/// by a final release that came before it, or that has a lower number.
fn parse_gitea(entry: &Entry, body: &[u8], have: Option<&str>) -> Result<Release, String> {
    let releases = release_list(entry, body)?;
    let release = releases
        .iter()
        .filter(|release| is_runtime_release(release))
        .find(|release| {
            let tag = release["tag_name"].as_str();
            have.is_some() && tag == have
                || release["prerelease"].as_bool() != Some(true)
                    && !have.is_some_and(|have| is_older(tag.unwrap_or_default(), have))
        })
        .ok_or_else(|| {
            format!(
                "{} has no runtime release on {}",
                entry.name,
                entry.host_name()
            )
        })?;
    gitea_release(entry, release)
}

/// Reads one release of a Gitea forge. It needs exactly one package, complete
/// in numbered parts for a split archive, and the project's `SHA256SUMS.txt`.
/// The digest is left empty for [`sum_for`] to fill in from that file.
fn gitea_release(entry: &Entry, release: &Value) -> Result<Release, String> {
    let tag = release["tag_name"].as_str().unwrap_or_default();
    if !safe_name(tag) || !is_runtime_release(release) {
        return Err(format!("The {} release has an unexpected tag", entry.name));
    }
    let assets = release["assets"].as_array().cloned().unwrap_or_default();
    let files: Vec<(String, u64)> = assets
        .iter()
        .filter_map(|asset| {
            Some((
                asset["name"].as_str()?.to_owned(),
                asset["size"].as_u64().unwrap_or(0),
            ))
        })
        .collect();
    if !files.iter().any(|(name, _)| name == SUMS) {
        return Err(format!(
            "The {} release {tag} has no {SUMS}, so it cannot be verified. Nothing was installed.",
            entry.name
        ));
    }
    let (asset, parts) = if entry.asset.split() {
        let mut joined: Option<&str> = None;
        let mut parts: Vec<(u32, &str, u64)> = vec![];
        for (name, size) in &files {
            let Some((whole, number)) = entry.asset.part(name) else {
                continue;
            };
            if joined.is_some_and(|known| known != whole) {
                return Err(format!(
                    "The {} release {tag} has more than one matching package",
                    entry.name
                ));
            }
            joined = Some(whole);
            parts.push((number, name, *size));
        }
        let joined = joined.ok_or_else(|| {
            format!(
                "The {} release {tag} has no package Pierhead knows",
                entry.name
            )
        })?;
        parts.sort_unstable();
        if parts
            .iter()
            .enumerate()
            .any(|(index, (number, _, _))| *number as usize != index + 1)
        {
            return Err(format!(
                "The {} release {tag} is missing a part of its package",
                entry.name
            ));
        }
        (
            joined.to_owned(),
            parts
                .into_iter()
                .map(|(_, name, size)| (name.to_owned(), size))
                .collect::<Vec<_>>(),
        )
    } else {
        let mut matching = files.iter().filter(|(name, _)| entry.asset.matches(name));
        let found = matching.next().cloned().ok_or_else(|| {
            format!(
                "The {} release {tag} has no package Pierhead knows",
                entry.name
            )
        })?;
        if matching.next().is_some() {
            return Err(format!(
                "The {} release {tag} has more than one matching package",
                entry.name
            ));
        }
        (found.0.clone(), vec![found])
    };
    // A size the server lists can be anything: add them without wrapping.
    let size = parts
        .iter()
        .try_fold(0u64, |total, (_, size)| total.checked_add(*size))
        .unwrap_or(u64::MAX);
    if !safe_name(&asset)
        || parts
            .iter()
            .any(|(name, size)| !safe_name(name) || *size == 0)
        || size > MAX_ASSET
    {
        return Err(format!(
            "The {} package has an unexpected file name or size",
            entry.name
        ));
    }
    Ok(Release {
        tag: tag.into(),
        asset,
        size,
        sha256: String::new(),
        updated: release["published_at"].as_str().unwrap_or_default().into(),
        parts,
        built: None,
        source_warning: None,
        extras_warning: None,
    })
}

/// The SHA-256 a `SHA256SUMS.txt` (`<hex>  <name>` lines) gives for `name`.
pub(crate) fn sum_for(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let (hex, file) = line.trim().split_once(char::is_whitespace)?;
        let file = file.trim_start().trim_start_matches('*');
        (file == name && hex.len() == 64 && hex.bytes().all(|byte| byte.is_ascii_hexdigit()))
            .then(|| hex.to_ascii_lowercase())
    })
}

pub(crate) fn curl(tools: &Tools, purpose: &str) -> Result<std::process::Command, String> {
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
            "--location",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--connect-timeout",
            "10",
            "--user-agent",
            "Pierhead",
        ]);
    Ok(command)
}

/// Why a document could not be read, with the host's status when it answered.
#[derive(Debug)]
pub(crate) struct Refused {
    pub status: Option<u16>,
    pub message: String,
}

impl From<String> for Refused {
    fn from(message: String) -> Self {
        Self {
            status: None,
            message,
        }
    }
}

impl From<Refused> for String {
    fn from(refused: Refused) -> Self {
        refused.message
    }
}

/// The status in the message of `curl --fail`.
fn refused_status(stderr: &str) -> Option<u16> {
    let (_, status) = stderr.split_once("returned error: ")?;
    status.get(..3)?.parse().ok()
}

/// Reads a small document (an API answer or a checksum file).
pub(crate) fn fetch_text(
    tools: &Tools,
    entry: &Entry,
    url: &str,
    accept: &str,
) -> Result<Vec<u8>, Refused> {
    let output = curl(tools, "Installing runtimes")?
        .args([
            "--max-time",
            "30",
            "--max-filesize",
            "4194304",
            "--header",
            accept,
        ])
        .arg(url)
        .output()
        .map_err(|error| format!("The HTTPS client could not start: {error}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(Refused {
            status: refused_status(&stderr),
            message: network_error(&stderr, entry),
        });
    }
    Ok(output.stdout)
}

/// The release of a project to take.
#[derive(Clone, Copy, Debug)]
pub enum Wanted<'a> {
    /// The newest final one, or the one that is installed when that is newer.
    Newest { have: Option<&'a str> },
    /// The one with this tag.
    Tag(&'a str),
}

/// Asks the project's host for a release.
pub(crate) fn fetch_release(
    tools: &Tools,
    entry: &Entry,
    wanted: Wanted,
) -> Result<Release, Refused> {
    if let Wanted::Tag(tag) = wanted
        && !safe_name(tag)
    {
        return Err(format!("{} has no version of that name.", entry.name).into());
    }
    let url = match wanted {
        Wanted::Newest { .. } => api_url(entry),
        Wanted::Tag(tag) => format!("{}/releases/tags/{tag}", entry.api()),
    };
    let release = match entry.source {
        Source::GitHub => {
            let body = fetch_text(tools, entry, &url, GITHUB_JSON)?;
            parse_release(entry, &body)?
        }
        Source::Gitea => {
            let body = fetch_text(tools, entry, &url, "Accept: application/json")?;
            let mut release = match wanted {
                Wanted::Newest { have } => parse_gitea(entry, &body, have)?,
                Wanted::Tag(_) => {
                    let release = serde_json::from_slice(&body).unwrap_or_default();
                    gitea_release(entry, &release)?
                }
            };
            let sums = fetch_text(
                tools,
                entry,
                &file_url(entry, &release.tag, SUMS),
                "Accept: text/plain",
            )?;
            release.sha256 = sum_for(&String::from_utf8_lossy(&sums), &release.asset)
                .ok_or_else(|| {
                    format!(
                        "The {} {SUMS} does not name {}, so it cannot be verified. Nothing was installed.",
                        entry.name, release.asset
                    )
                })?;
            release
        }
        Source::Radicle => return Err(no_package(entry).into()),
    };
    match wanted {
        Wanted::Tag(tag) if release.tag != tag => {
            Err(format!("{} did not return {tag}.", entry.host_name()).into())
        }
        _ => Ok(release),
    }
}

const GITHUB_JSON: &str = "Accept: application/vnd.github+json";

/// A version a project publishes, with what it says about it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Published {
    /// What an install asks for: the tag, or the commit of a version that is
    /// built from a signed history.
    pub id: String,
    pub version: String,
    pub prerelease: bool,
    /// The day, as `2026-12-26`.
    pub released: String,
    /// What is downloaded. 0 when that is not known before.
    pub size: u64,
    pub changelog: String,
}

/// The longest text of one version that is kept.
const MAX_NOTES: usize = 64 * 1024;

/// A text from a project, cut to a length the page can show.
pub(crate) fn notes(text: &str) -> String {
    let mut end = text.len().min(MAX_NOTES);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].trim().to_owned()
}

/// Asks the project's host for the versions that can be installed, the newest
/// first. One without a package for Linux or without a checksum is left out.
pub(crate) fn fetch_published(tools: &Tools, entry: &Entry) -> Result<Vec<Published>, Refused> {
    let (url, accept) = match (entry.source, entry.tag.as_deref()) {
        (Source::Radicle, _) => return Err(no_package(entry).into()),
        (Source::GitHub, Some(_)) => (api_url(entry), GITHUB_JSON),
        (Source::GitHub, None) => (format!("{}/releases?per_page=30", entry.api()), GITHUB_JSON),
        (Source::Gitea, _) => (api_url(entry), "Accept: application/json"),
    };
    let body = fetch_text(tools, entry, &url, accept)?;
    Ok(published(entry, &body)?)
}

fn published(entry: &Entry, body: &[u8]) -> Result<Vec<Published>, String> {
    let releases = match entry.tag {
        Some(_) => vec![serde_json::from_slice(body).unwrap_or_default()],
        None => release_list(entry, body)?,
    };
    let view = |value: &Value| {
        let release = match entry.source {
            Source::GitHub => github_release(entry, value),
            _ => gitea_release(entry, value),
        }
        .ok()?;
        let day = value["published_at"].as_str().unwrap_or_default();
        Some(Published {
            id: release.tag.clone(),
            version: release.tag,
            prerelease: value["prerelease"].as_bool() == Some(true),
            released: day.get(..10).unwrap_or_default().to_owned(),
            size: release.size,
            changelog: notes(value["body"].as_str().unwrap_or_default()),
        })
    };
    Ok(releases.iter().filter_map(view).collect())
}

/// PengVIn is built from its source and never comes through here
/// (`pengvin_build.rs`).
fn no_package(entry: &Entry) -> String {
    format!("{} publishes no package to download.", entry.name)
}

fn network_error(stderr: &str, entry: &Entry) -> String {
    format!(
        "Could not get {}: {}",
        entry.name,
        network_reason(entry.host_name(), stderr)
    )
}

/// What went wrong at `host`, from curl's message.
pub(crate) fn network_reason(host: &str, stderr: &str) -> String {
    let status = refused_status(stderr);
    if matches!(status, Some(403 | 429)) {
        format!("{host} refused the request because of its rate limit. Try again in an hour.")
    } else if status == Some(451) {
        format!("{host} blocks the project.")
    } else if status == Some(404) {
        format!("{host} did not find the release.")
    } else if stderr.contains("resolve host") || stderr.contains("connect") {
        format!("{host} could not be reached. Check the network connection.")
    } else if stderr.contains("timed out") {
        "The connection timed out.".to_owned()
    } else {
        "The download failed.".to_owned()
    }
}

/// Downloads the `size` bytes at `url` into `target` and continues what an
/// earlier try left there. `progress` gets the bytes so far, and `explain`
/// makes the error of curl's message. The caller checks the digest.
pub(crate) fn fetch_file(
    tools: &Tools,
    url: &str,
    size: u64,
    target: &Path,
    cancel: &CancelToken,
    progress: impl Fn(u64),
    explain: impl Fn(&str) -> String,
) -> Result<(), String> {
    let received = || fs::metadata(target).map_or(0, |meta| meta.len());
    if received() == size {
        return Ok(());
    }
    let mut child = curl(tools, "Installing runtimes")?
        .args(["--retry", "2", "--max-time", "3600", "--max-filesize"])
        .arg(size.to_string())
        .args(["--continue-at", "-", "--output"])
        .arg(target)
        .arg(url)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("The HTTPS client could not start: {error}"))?;
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
            break status;
        }
        if cancel.is_cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            return cancel.check();
        }
        progress(received());
        std::thread::sleep(Duration::from_millis(250));
    };
    if status.success() {
        return Ok(());
    }
    let mut stderr = String::new();
    if let Some(mut pipe) = child.stderr.take() {
        let _ = pipe.read_to_string(&mut stderr);
    }
    Err(explain(&stderr))
}

/// Downloads the release's files and joins them into `destination`, which
/// holds the package afterwards, and reports the bytes so far.
fn download(
    tools: &Tools,
    entry: &Entry,
    release: &Release,
    destination: &Path,
    cancel: &CancelToken,
) -> Result<(), String> {
    let files = release.files();
    let single = files.len() == 1;
    let mut done = 0;
    for (name, size) in files {
        let target = if single {
            destination.to_path_buf()
        } else {
            destination.with_file_name(format!("{name}.part"))
        };
        fetch_file(
            tools,
            &file_url(entry, &release.tag, &name),
            size,
            &target,
            cancel,
            |received| report(&entry.id, "Downloading", done + received, release.size),
            |stderr| format!("{} Nothing was installed.", network_error(stderr, entry)),
        )?;
        if !single {
            join_part(&target, destination)?;
        }
        done += size;
    }
    Ok(())
}

/// Appends a downloaded part to the package and removes it.
fn join_part(part: &Path, package: &Path) -> Result<(), String> {
    let mut input = storage::regular_file(part).map_err(|error| error.to_string())?;
    let mut output = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(package)
        .map_err(|error| error.to_string())?;
    std::io::copy(&mut input, &mut output).map_err(|error| error.to_string())?;
    fs::remove_file(part).map_err(|error| error.to_string())
}

pub(crate) fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file = storage::regular_file(path).map_err(|error| error.to_string())?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; 1 << 20];
    loop {
        let read = file.read(&mut buffer).map_err(|error| error.to_string())?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

/// The commit a release tag points at, from the project's host.
pub fn tag_commit(tools: &Tools, entry: &Entry, tag: &str) -> Result<String, String> {
    if !safe_name(tag) {
        return Err(format!("{tag} is not a tag name Pierhead accepts"));
    }
    let (url, accept) = match entry.source {
        Source::GitHub => (
            format!("{}/commits/refs/tags/{tag}", entry.api()),
            "Accept: application/vnd.github+json",
        ),
        Source::Gitea => (
            format!("{}/tags/{tag}", entry.api()),
            "Accept: application/json",
        ),
        Source::Radicle => return Err(no_package(entry)),
    };
    let body: Value = serde_json::from_slice(&fetch_text(tools, entry, &url, accept)?)
        .map_err(|error| format!("The tag answer is not JSON: {error}"))?;
    let sha = match entry.source {
        Source::GitHub => &body["sha"],
        _ => &body["commit"]["sha"],
    };
    sha.as_str()
        .filter(|sha| sha.len() == 40 && sha.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .map(str::to_ascii_lowercase)
        .ok_or_else(|| "The answer names no commit for the tag".to_owned())
}

/// Checks the `build-info.json` a package carries (VIctory Bogdy's) against
/// the release: the commit it names must be the tag's commit, it must not
/// be built from uncommitted changes, and the SHA-256 it records must be the
/// program's. Returns why the package cannot be traced to its tag, or
/// `None` when it can or carries no build info. `tag_commit` looks the tag
/// up.
pub fn check_source(
    entry: &Entry,
    release: &Release,
    package: &Path,
    tag_commit: impl FnOnce(&str) -> Result<String, String>,
) -> Option<String> {
    let path = package.join("build-info.json");
    // A build record is a few hundred bytes.
    if fs::symlink_metadata(&path).ok()?.len() > 64 * 1024 {
        return Some(format!(
            "The {} {} build-info.json is too large to read.",
            entry.name, release.tag
        ));
    }
    let text = fs::read_to_string(path).ok()?;
    let lead = format!("This {} {} package", entry.name, release.tag);
    let info: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap_or_default();
    let commit = info["commit"]
        .as_str()
        .filter(|commit| {
            (7..=40).contains(&commit.len()) && commit.bytes().all(|byte| byte.is_ascii_hexdigit())
        })
        .map(str::to_ascii_lowercase);
    let Some(commit) = commit else {
        return Some(format!(
            "{lead} names no commit it was built from in its build-info.json, so it cannot be traced to the published source."
        ));
    };
    let mut found = vec![];
    match tag_commit(&release.tag) {
        Ok(tagged) if tagged.starts_with(&commit) => {}
        Ok(tagged) => found.push(format!(
            "{lead} says it was built from commit {commit}, but the {} tag is commit {}. The program cannot be traced to the published source.",
            release.tag,
            &tagged[..12.min(tagged.len())]
        )),
        Err(error) => found.push(format!(
            "Pierhead could not look up the {} tag to check which source this package was built from: {error}",
            release.tag
        )),
    }
    if info["dirty"].as_bool() == Some(true) {
        found.push(format!(
            "{lead} was built from uncommitted changes, which no published source holds."
        ));
    }
    if let Some(recorded) = info["sha256"].as_str() {
        let program = binary(entry);
        let actual = sha256_file(&package.join(&program)).unwrap_or_default();
        if !recorded.eq_ignore_ascii_case(&actual) {
            found.push(format!(
                "Its {program} does not match the SHA-256 in its build-info.json."
            ));
        }
    }
    (!found.is_empty()).then(|| found.join(" "))
}

/// Downloads `release` into a staging folder and verifies and unpacks it.
/// Nothing downloaded runs.
pub fn download_and_stage(
    tools: &Tools,
    data: &Path,
    entry: &Entry,
    release: &Release,
    cancel: &CancelToken,
) -> Result<Staged, String> {
    stage(data, entry, release, |path| {
        download(tools, entry, release, path, cancel)
    })
}

/// A verified package waiting in a staging folder.
pub struct Staged {
    dir: crate::staging::StagingDir,
    /// The package root below the staging folder, `app` or `app/<top folder>`.
    package: String,
}

impl Staged {
    /// The package root, as it will be the installed `app/`.
    pub fn package(&self) -> PathBuf {
        self.dir.path().join(&self.package)
    }
}

/// A new staging folder below `<data>/runtimes/.staging`, removed unless
/// it is committed.
pub(crate) fn staging(data: &Path, id: &str) -> Result<crate::staging::StagingDir, String> {
    let runtimes = data.join(RUNTIMES);
    storage::private_dir(&runtimes).map_err(|error| error.to_string())?;
    let area = StagingArea::new(&runtimes.join(".staging")).map_err(|error| error.to_string())?;
    area.create(id).map_err(|error| error.to_string())
}

/// A package put together in `dir`, rooted at `package` below it.
pub(crate) fn staged(dir: crate::staging::StagingDir, package: String) -> Staged {
    Staged { dir, package }
}

/// Refuses a package without the executable or the Linux script the
/// generated wrapper starts.
pub(crate) fn check_layout(entry: &Entry, staged: &Staged) -> Result<(), String> {
    let package = staged.dir.path().join(&staged.package);
    let executable = binary(entry);
    if !package.join(&executable).is_file() {
        return Err(format!(
            "The {} package does not contain {executable}. Its layout changed; Pierhead cannot start it yet.",
            entry.name
        ));
    }
    if let Some(script) = linux_script(entry)
        && !package.join(script).is_file()
    {
        return Err(format!(
            "The {} package does not contain {script}. Its layout changed; Pierhead cannot start it yet.",
            entry.name
        ));
    }
    Ok(())
}

/// Downloads with `fetch` into a staging folder below `<data>/runtimes`,
/// verifies the digest and unpacks the package.
fn stage(
    data: &Path,
    entry: &Entry,
    release: &Release,
    fetch: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<Staged, String> {
    let dir = staging(data, &entry.id)?;
    let file = dir.path().join(&release.asset);
    fetch(&file)?;
    report(&entry.id, "Verifying", release.size, release.size);
    let digest = sha256_file(&file)?;
    if digest != release.sha256 {
        return Err(format!(
            "The downloaded {} package does not match the SHA-256 {}. Nothing was installed.",
            entry.name,
            match entry.source {
                Source::GitHub => "GitHub records for it",
                _ => "the project publishes for it",
            }
        ));
    }
    let app = dir.path().join("app");
    fs::create_dir(&app).map_err(|error| error.to_string())?;
    let mut package = "app".to_owned();
    match Format::from_name(&release.asset) {
        Some(format) => {
            report(&entry.id, "Unpacking", release.size, release.size);
            archive::extract(&file, format, &app, Policy::RUNTIME, &CancelToken::new()).map_err(
                |error| format!("The {} package cannot be unpacked: {error}", entry.name),
            )?;
            // A package with a single top folder (LarpCity's `Larp/`) is used
            // from that folder.
            let entries: Vec<_> = fs::read_dir(&app)
                .map_err(|error| error.to_string())?
                .flatten()
                .collect();
            if let [only] = entries.as_slice()
                && only.file_type().is_ok_and(|kind| kind.is_dir())
                && let Some(name) = only.file_name().to_str()
            {
                package = format!("app/{name}");
            }
            fs::remove_file(&file).map_err(|error| error.to_string())?;
        }
        None => fs::rename(&file, app.join(&release.asset)).map_err(|error| error.to_string())?,
    }
    let staged = Staged { dir, package };
    check_layout(entry, &staged)?;
    Ok(staged)
}

/// Stages `bytes` as the downloaded release file.
#[cfg(test)]
pub fn stage_bytes(
    data: &Path,
    entry: &Entry,
    release: &Release,
    bytes: &[u8],
) -> Result<Staged, String> {
    stage(data, entry, release, |path| {
        fs::write(path, bytes).map_err(|error| error.to_string())
    })
}

/// The executable whose digest Accept & Play shows, relative to the package.
fn binary(entry: &Entry) -> String {
    match entry.kind {
        Kind::LarpLinux => "bin/larp.exe".into(),
        Kind::Vodka => "vodka.exe".into(),
        Kind::VictoryBogdy => "victory-amd.exe".into(),
        Kind::Pengvin => "pengvin".into(),
    }
}

fn linux_script(entry: &Entry) -> Option<&'static str> {
    match entry.kind {
        Kind::LarpLinux | Kind::Vodka => Some("linux/run.sh"),
        Kind::VictoryBogdy => Some("linux/play.sh"),
        Kind::Pengvin => None,
    }
}

/// Puts a staged package in place of the installed one, which is kept as the
/// previous version ([`crate::runtime_kept`]), and writes the wrapper,
/// descriptor and install record. `state/` is never touched. The caller holds
/// the launcher's operation lease and no session is running.
pub fn place(
    data: &Path,
    entry: &Entry,
    release: &Release,
    staged: Staged,
) -> Result<PathBuf, String> {
    let root = root(data, &entry.id);
    storage::private_dir(&root).map_err(|error| error.to_string())?;
    // The save and cache folders the descriptor names exist before the
    // first Play, so Saves can list and back them up.
    for folder in ["state/data", "state/cache"] {
        fs::create_dir_all(root.join(folder)).map_err(|error| error.to_string())?;
    }
    // Earlier launchers left this when they were stopped at the wrong moment.
    let old = root.join("app.old");
    if fs::symlink_metadata(&old).is_ok() {
        crate::staging::remove_tree(&old).map_err(|error| error.to_string())?;
    }
    // One from before the launcher recorded it can be gone back to as well.
    if let Some(mut had) = installed(data, &entry.id).filter(|had| had.entry.is_none()) {
        had.entry = installed_entry(data, &entry.id);
        storage::write_json(&root.join(RECORD), &had).map_err(|error| error.to_string())?;
    }
    let package = staged.package.clone();
    runtime_kept::replace(
        &root,
        |app| {
            staged
                .dir
                .commit(Some(&package), app)
                .map_err(|error| format!("Could not put the new {} in place: {error}", entry.name))
        },
        || {
            write_launch_files(&root, entry, release)?;
            write_record(&root, entry, release, storage::now())
        },
    )?;
    Ok(root)
}

/// Brings the generated files and the record of an installed copy up to date
/// without touching its package, for an update to the release it already is.
pub fn renew(data: &Path, entry: &Entry, release: &Release) -> Result<PathBuf, String> {
    let root = root(data, &entry.id);
    let installed_at =
        installed(data, &entry.id).map_or_else(storage::now, |installed| installed.installed_at);
    write_launch_files(&root, entry, release)?;
    write_record(&root, entry, release, installed_at)?;
    Ok(root)
}

fn write_record(
    root: &Path,
    entry: &Entry,
    release: &Release,
    installed_at: u64,
) -> Result<(), String> {
    storage::write_json(
        &root.join(RECORD),
        &Installed {
            tag: release.tag.clone(),
            asset: release.asset.clone(),
            sha256: release.sha256.clone(),
            updated: release.updated.clone(),
            installed_at,
            built: release.built.clone(),
            source_warning: release.source_warning.clone(),
            extras_warning: release.extras_warning.clone(),
            entry: Some(entry.clone()),
        },
    )
    .map_err(|error| error.to_string())
}

/// Writes the wrapper and descriptor this launcher generates for `release`.
pub(crate) fn write_launch_files(
    root: &Path,
    entry: &Entry,
    release: &Release,
) -> Result<(), String> {
    let wrapper = root.join(WRAPPER);
    storage::write_text(&wrapper, &wrapper_script(entry, release))
        .map_err(|error| error.to_string())?;
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o755))
        .map_err(|error| error.to_string())?;
    let descriptor = serde_json::to_string_pretty(&descriptor(entry, release))
        .map_err(|error| error.to_string())?;
    storage::write_text(&root.join(DESCRIPTOR), &format!("{descriptor}\n"))
        .map_err(|error| error.to_string())
}

impl Installed {
    /// The release this record describes, as far as the generated launch
    /// files need it.
    pub fn release(&self) -> Release {
        Release {
            tag: self.tag.clone(),
            asset: self.asset.clone(),
            size: 0,
            sha256: self.sha256.clone(),
            updated: self.updated.clone(),
            parts: vec![],
            built: self.built.clone(),
            source_warning: self.source_warning.clone(),
            extras_warning: self.extras_warning.clone(),
        }
    }
}

/// True when the wrapper and descriptor in `root` are exactly the ones this
/// launcher generates for `release`.
pub fn launch_files_current(root: &Path, entry: &Entry, release: &Release) -> bool {
    let Ok(descriptor) = serde_json::to_string_pretty(&descriptor(entry, release)) else {
        return false;
    };
    fs::read_to_string(root.join(WRAPPER)).is_ok_and(|text| text == wrapper_script(entry, release))
        && fs::read_to_string(root.join(DESCRIPTOR))
            .is_ok_and(|text| text == format!("{descriptor}\n"))
}

/// True when `installed` already is `release`.
pub fn current(installed: Option<&Installed>, release: &Release) -> bool {
    installed.is_some_and(|installed| match &release.built {
        Some(built) => installed
            .built
            .as_ref()
            .is_some_and(|had| had.commit == built.commit),
        None => {
            installed.built.is_none()
                && installed.tag == release.tag
                && installed.sha256 == release.sha256
        }
    })
}

/// The value of every game setting below that leaves it to the game: the
/// wrapper then sets no variable, and the setting stays in the game's own menu
/// (F10). A variable fixes the setting for the session and locks it there.
const IN_GAME: &str = "game";
const IN_GAME_LABEL: &str = "Set in the game (F10)";

/// The game settings that a larp-based runtime takes from `LARP_*` variables,
/// as its own settings table (`crates/larp-game/src/settings.rs`) declares
/// them. Each runtime's list holds only the values that runtime accepts.
/// LarpCity's run.sh sets its own defaults, so it keeps its own options above.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct GameSettings {
    resolutions: &'static [&'static str],
    frame_rates: &'static [&'static str],
    /// `LARP_DISPLAY_MODE` (borderless or windowed).
    window_mode: bool,
    /// XeSS as an upscaler and a frame generator.
    xess: bool,
    /// The `ultra quality` upscaler mode.
    ultra_quality: bool,
}

impl GameSettings {
    fn of(kind: Kind) -> Option<Self> {
        match kind {
            // skuza-oss/vodka v0.7.6.
            Kind::Vodka => Some(Self {
                resolutions: &[
                    "3840x2400",
                    "3840x2160",
                    "3440x1440",
                    "2560x1600",
                    "2560x1440",
                    "1920x1200",
                    "1920x1080",
                    "1680x1050",
                    "1664x936",
                    "1280x800",
                    "1280x720",
                ],
                frame_rates: &["20", "30", "40", "60"],
                window_mode: true,
                xess: true,
                ultra_quality: true,
            }),
            // LarpCity and VIctory Bogdy have their own options.
            Kind::LarpLinux | Kind::VictoryBogdy | Kind::Pengvin => None,
        }
    }

    fn options(self) -> Vec<Value> {
        let choice = in_game_option;
        let mut upscalers = vec![
            ("off", "The game's own"),
            ("dlss", "NVIDIA DLSS"),
            ("fsr", "AMD FSR"),
        ];
        let mut generators = vec![("dlss", "NVIDIA DLSS"), ("fsr", "AMD FSR")];
        if self.xess {
            upscalers.push(("xess", "Intel XeSS"));
            generators.push(("xess", "Intel XeSS"));
        }
        let mut modes = vec![("native", "Native (anti-aliasing only)")];
        if self.ultra_quality {
            modes.push(("ultra-quality", "Ultra quality"));
        }
        modes.extend([
            ("quality", "Quality"),
            ("balanced", "Balanced"),
            ("performance", "Performance"),
            ("ultra-performance", "Ultra performance"),
        ]);
        let mut options = vec![choice(
            "resolution",
            "Output resolution",
            "The size of the game's window and picture. It is set once, at start.",
            "RUNTIME_RESOLUTION",
            self.resolutions
                .iter()
                .map(|size| ((*size).to_owned(), size.replace('x', " × ")))
                .collect(),
        )];
        if self.window_mode {
            options.push(choice(
                "window-mode",
                "Window mode",
                "Borderless fills the monitor. Alt+Enter switches while playing.",
                "RUNTIME_DISPLAY_MODE",
                own(&[("borderless", "Borderless"), ("windowed", "Windowed")]),
            ));
        }
        options.extend([
            choice(
                "fps",
                "Frame rate",
                "Frames a second the game aims for.",
                "RUNTIME_FRAME_RATE",
                self.frame_rates
                    .iter()
                    .map(|rate| ((*rate).to_owned(), format!("{rate} FPS")))
                    .collect(),
            ),
            choice(
                "upscaler",
                "Upscaler",
                "What upscales the picture in place of the game's own.",
                "RUNTIME_UPSCALER",
                own(&upscalers),
            ),
            choice(
                "upscaler-mode",
                "Upscaler mode",
                "Render size while an upscaler runs. Lower sizes are faster and less sharp.",
                "RUNTIME_UPSCALER_MODE",
                own(&modes),
            ),
            choice(
                "sharpening",
                "Upscaler sharpening",
                "Sharpening of the upscaled picture. None with the game's own upscaler.",
                "RUNTIME_SHARPENING",
                own(&[
                    ("off", "Off"),
                    ("0.2", "0.2"),
                    ("0.4", "0.4"),
                    ("0.6", "0.6"),
                    ("0.8", "0.8"),
                    ("1", "1.0"),
                ]),
            ),
            choice(
                "frame-generation",
                "Frame generation",
                "Pictures generated between the game's frames. Needs an upscaler other than the game's own.",
                "RUNTIME_FRAME_GENERATION",
                own(&[("off", "Off"), ("2x", "2×"), ("3x", "3×"), ("4x", "4×")]),
            ),
            choice(
                "frame-generator",
                "Frame generator",
                "What generates the extra pictures. FSR makes one between each pair of frames.",
                "RUNTIME_FRAME_GENERATOR",
                own(&generators),
            ),
            choice(
                "reflex",
                "NVIDIA Reflex",
                "Lowers input latency on NVIDIA cards. Boost also keeps the card at its highest clock.",
                "RUNTIME_REFLEX",
                own(&[("off", "Off"), ("on", "On"), ("boost", "On + Boost")]),
            ),
        ]);
        options
    }

    fn groups(self) -> Value {
        let display = if self.window_mode {
            json!(["resolution", "window-mode", "fps"])
        } else {
            json!(["resolution", "fps"])
        };
        json!([
            { "id": "display", "label": "Display", "options": display },
            {
                "id": "rendering",
                "label": "Rendering",
                "options": [
                    "upscaler", "upscaler-mode", "sharpening",
                    "frame-generation", "frame-generator", "reflex", "console"
                ]
            }
        ])
    }
}

/// An option whose default, [`IN_GAME`], leaves the setting to the game.
fn in_game_option(
    id: &str,
    label: &str,
    description: &str,
    env: &str,
    values: Vec<(String, String)>,
) -> Value {
    let mut all = serde_json::Map::new();
    all.insert(IN_GAME.into(), IN_GAME_LABEL.into());
    for (value, name) in values {
        all.insert(value, name.into());
    }
    json!({
        "id": id,
        "label": label,
        "description": description,
        "env": env,
        "default": IN_GAME,
        "values": all,
        "advanced": false
    })
}

fn own(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(value, name)| ((*value).to_owned(), (*name).to_owned()))
        .collect()
}

/// VIctory Bogdy's game menu (F10) rows that its own launcher can set for a
/// start (`launcher/src-tauri/src/f10.rs`, engine V2.4): the wrapper sends a
/// choice as the row's start value in `VICTORY_F10_START`, so the row stays
/// changeable in F10 and `settings.ini` is not written. The output size goes
/// as the `RESOLUTION` switch, and frame generation as the
/// `FRAME_GENERATOR`/`FRAME_GENERATION` switches, as that launcher does.
fn bogdy_options() -> Vec<Value> {
    let start = "Set in the game (F10) keeps the game's setting; another choice applies to every session started here, and F10 cannot change it then.";
    vec![
        in_game_option(
            "resolution",
            "Output resolution",
            "The size of the game's window and picture.",
            "RUNTIME_RESOLUTION",
            BOGDY_RESOLUTIONS
                .iter()
                .map(|size| ((*size).to_owned(), size.replace('x', " × ")))
                .collect(),
        ),
        in_game_option(
            "window-mode",
            "Window mode",
            start,
            "RUNTIME_DISPLAY_MODE",
            own(&[("borderless", "Borderless"), ("windowed", "Windowed")]),
        ),
        in_game_option(
            "vsync",
            "Vertical sync",
            start,
            "RUNTIME_VSYNC",
            own(&[("off", "Off"), ("on", "On")]),
        ),
        in_game_option(
            "fps",
            "Frame rate",
            "Frames a second the game aims for.",
            "RUNTIME_FRAME_RATE",
            own(&[
                ("20", "20 FPS"),
                ("30", "30 FPS"),
                ("40", "40 FPS"),
                ("60", "60 FPS"),
                ("120", "120 FPS"),
                ("unlimited", "Unlimited"),
            ]),
        ),
        in_game_option(
            "upscaler",
            "Upscaler",
            "What upscales the picture.",
            "RUNTIME_UPSCALER",
            own(&[
                ("off", "The game's own"),
                ("fsr", "AMD FSR"),
                ("xess", "Intel XeSS"),
            ]),
        ),
        in_game_option(
            "upscaler-mode",
            "Upscaler mode",
            "Render size while an upscaler runs. Lower sizes are faster and less sharp.",
            "RUNTIME_UPSCALER_MODE",
            own(&[
                ("native", "Native (anti-aliasing only)"),
                ("ultra-quality", "Ultra quality"),
                ("quality", "Quality"),
                ("balanced", "Balanced"),
                ("performance", "Performance"),
                ("ultra-performance", "Ultra performance"),
            ]),
        ),
        in_game_option(
            "sharpening",
            "Upscaler sharpening",
            start,
            "RUNTIME_SHARPENING",
            own(&[
                ("off", "Off"),
                ("0.2", "0.2"),
                ("0.4", "0.4"),
                ("0.6", "0.6"),
                ("0.8", "0.8"),
                ("1", "1.0"),
            ]),
        ),
        in_game_option(
            "fsr-version",
            "FSR version",
            "FSR 4 needs a Radeon RX 9000 card.",
            "RUNTIME_FSR_VERSION",
            own(&[("4", "FSR 4"), ("3.1", "FSR 3.1")]),
        ),
        in_game_option(
            "frame-generation",
            "Frame generation",
            "One picture generated between each pair of frames, by AMD FSR or Intel XeSS.",
            "RUNTIME_FRAME_GENERATION",
            own(&[("off", "Off"), ("fsr", "AMD FSR"), ("xess", "Intel XeSS")]),
        ),
        in_game_option(
            "ray-tracing",
            "Ray tracing",
            "Lite is lighter on the card than Full.",
            "RUNTIME_RAY_TRACING",
            own(&[("off", "Off"), ("lite", "Lite"), ("full", "Full")]),
        ),
        in_game_option(
            "antilag",
            "AMD Anti-Lag 2",
            "Lowers input latency.",
            "RUNTIME_ANTILAG",
            own(&[("off", "Off"), ("on", "On")]),
        ),
        json!({
            "id": "shaders",
            "label": "Shaders",
            "description": "Before the game starts: Play shows how far they are. That happens once for each version and graphics driver, and takes minutes. Left to the game, it does the same at its own start.",
            "env": "RUNTIME_SHADERS",
            "default": "before",
            "values": { "before": "Prepare before the game starts", "game": "Leave to the game" },
            "advanced": false
        }),
    ]
}

/// The output sizes VIctory Bogdy's menu offers.
const BOGDY_RESOLUTIONS: [&str; 11] = [
    "1280x720",
    "1920x1080",
    "1920x1200",
    "2560x1080",
    "2560x1440",
    "2560x1600",
    "3440x1440",
    "3840x1600",
    "3840x2160",
    "3840x2400",
    "5120x1440",
];

/// The user-supplied descriptor for an installed release.
fn descriptor(entry: &Entry, release: &Release) -> Value {
    let console = json!({
        "id": "console",
        "label": "Console profile",
        "description": "The console the game is told it runs on. Series S uses less memory.",
        "env": CONSOLE_ENV,
        "default": "series-x",
        "values": { "series-x": "Series X", "series-s": "Series S" },
        "advanced": false
    });
    // LarpCity's run.sh sets these through the environment, which locks them
    // in the game's own settings menu (F10): the launcher offers them instead.
    let larpcity = entry.kind == Kind::LarpLinux;
    // LarpCity and VODKA load native mods themselves; their wrappers follow
    // the modded-session protocol (PRELUDE).
    let mods = matches!(entry.kind, Kind::LarpLinux | Kind::Vodka)
        .then(|| json!({ "formats": ["dll", "asi"], "asiHosts": ["vicehook.dll"] }));
    let mut options = vec![console];
    let mut groups = json!([]);
    if larpcity {
        options.extend([
            json!({
                "id": "upscaler",
                "label": "Upscaler",
                "description": "What upscales the picture. Automatic uses FSR on AMD cards and DLSS on NVIDIA cards that have it.",
                "env": "RUNTIME_UPSCALER",
                "default": "auto",
                "values": { "auto": "Automatic", "fsr": "AMD FSR", "dlss": "NVIDIA DLSS", "off": "The game's own" },
                "advanced": false
            }),
            json!({
                "id": "upscaler-mode",
                "label": "Upscaler mode",
                "description": "Render size while FSR or DLSS upscales. Lower sizes are faster and less sharp.",
                "env": "RUNTIME_UPSCALER_MODE",
                "default": "balanced",
                "values": {
                    "native": "Native (anti-aliasing only)",
                    "ultra-quality": "Ultra quality",
                    "quality": "Quality",
                    "balanced": "Balanced",
                    "performance": "Performance",
                    "ultra-performance": "Ultra performance"
                },
                "advanced": false
            }),
            json!({
                "id": "fps",
                "label": "Frame rate",
                "description": "Frames a second the game aims for. The game's own is 30.",
                "env": "RUNTIME_FRAME_RATE",
                "default": "60",
                "values": { "30": "30 FPS", "40": "40 FPS", "60": "60 FPS", "120": "120 FPS", "240": "240 FPS" },
                "advanced": false
            }),
        ]);
        groups = json!([
            { "id": "display", "label": "Display", "options": ["fps"] },
            { "id": "rendering", "label": "Rendering", "options": ["upscaler", "upscaler-mode", "console"] }
        ]);
    } else if let Some(game) = GameSettings::of(entry.kind) {
        options.extend(game.options());
        groups = game.groups();
    } else if entry.kind == Kind::VictoryBogdy {
        options.extend(bogdy_options());
        groups = json!([
            { "id": "display", "label": "Display", "options": ["resolution", "window-mode", "vsync", "fps"] },
            {
                "id": "rendering",
                "label": "Rendering",
                "options": [
                    "upscaler", "upscaler-mode", "sharpening", "fsr-version", "frame-generation",
                    "ray-tracing", "antilag", "console", "shaders"
                ]
            }
        ]);
    }
    // The wrapper keeps the game offline unless this allows the network.
    options.push(json!({
        "id": "network",
        "label": "Network access",
        "description": "Blocked runs the game without network, so its own crash reporter cannot upload memory dumps. The game does not need the network to play. The one-time setup on first Play still downloads what it needs. Blocking needs bubblewrap.",
        "env": "RUNTIME_NETWORK",
        "default": "blocked",
        "values": { "blocked": "Blocked", "allowed": "Allowed" },
        "advanced": false
    }));
    if let Some(groups) = groups.as_array_mut() {
        groups.push(json!({ "id": "network", "label": "Network", "options": ["network"] }));
    }
    // The larp-based runtimes keep the game's own data folder in state/data:
    // versioned saves in `7952987A/saves`, as the CNF builds do, so Saves can
    // add saves from another profile.
    let save_layout = json!({ "namespace": "7952987A/saves", "versioning": "numbered" });
    let mut descriptor = json!({
        "version": 2,
        "id": entry.id,
        "family": if entry.kind == Kind::VictoryBogdy { "Victory" } else { "Cnf" },
        "name": entry.name,
        "revision": release.tag,
        "release": release.tag,
        "provenance": match &release.built {
            Some(built) => format!(
                "{BUILT}{} at {} ({} @ {})",
                entry.web(),
                release.tag,
                built.git_ref,
                built.commit.get(..12).unwrap_or(&built.commit)
            ),
            None => format!(
                "{PROVENANCE}{}/releases/tag/{} · {} · SHA-256 {}",
                entry.web(), release.tag, release.asset, release.sha256
            ),
        },
        "upstream": entry.web(),
        "wrapper": WRAPPER,
        "wrapperHash": "",
        "launchRoot": "environment",
        "binary": format!("app/{}", binary(entry)),
        "binaryHash": "",
        "cacheRoot": "state/cache",
        "cacheCompatibility": format!("{} {}", entry.name, release.tag),
        "profile": entry.id,
        "savePath": "state/data",
        "saveLayout": save_layout,
        "modes": [{
            "id": "default",
            "output": "Set in the game",
            "internal": "Set by the runtime",
            "upscaler": "Runtime default",
            "quality": "Runtime default",
            "frameGeneration": "Runtime default"
        }],
        "presets": { "Recommended": "default" },
        "options": options,
        "optionGroups": groups,
        "marker": null,
        "rayTracing": null,
        "shaderSet": null,
        "recording": null,
        "benchmark": null,
        "shaderPreparation": null,
        "launchProfile": "generic",
        "gameDirArg": { "position": 2 }
    });
    if let Some(mods) = mods {
        descriptor["mods"] = mods;
    }
    descriptor
}

const PRELUDE: &str = r#"#!/usr/bin/env bash
# Generated by Pierhead for @NAME@ @TAG@ (@URL@).
# Replaced on every install or update; do not edit.
# Called as: vi-launch.sh <mode> <game folder>
set -euo pipefail
root="${VI_INSTALLATION_ROOT:?Pierhead did not name the installation}"
app="$root/app"
state="$root/state"
console="${RUNTIME_CONSOLE:-series-x}"
mkdir -p "$state/data" "$state/cache"

# Modded Play (VI_SESSION=modded): Pierhead names this mod profile's own
# folders for saves, the Wine prefix and settings, and the prepared mods in
# VI_MOD_DEPLOYMENT. The vanilla saves and prefix are never used then; the
# shader cache and the downloaded upscaler files are shared.
marks="$state"
modded=""
preparing=""
mod_folder() {
    local i kind source
    for ((i = 0; i < ${VI_MOD_STATE_COUNT:-0}; i++)); do
        kind="VI_MOD_STATE_${i}_KIND"
        source="VI_MOD_STATE_${i}_SOURCE"
        if [[ "${!kind:-}" == "$1" && -n "${!source:-}" ]]; then
            printf '%s\n' "${!source}"
            return
        fi
    done
    echo "Pierhead did not name the modded $1 folder." >&2
    return 1
}
if [[ "${VI_SESSION:-}" == modded ]]; then
    modded=1
    # The same mods in a folder that stays, where they can keep their settings.
    mods="${VI_MOD_FOLDER:-${VI_MOD_DEPLOYMENT:?Pierhead did not name the prepared mods}}"
    mod_saves="$(mod_folder saves)"
    mod_prefix="$(mod_folder wine-prefix)"
    mod_config="$(mod_folder config)"
    marks="$mod_config"
fi

# The game executable below the game folder chosen in Settings.
game_exe() {
    local dir="${1:-}" candidate
    if [[ -z "$dir" ]]; then
        echo "No game folder was passed. Choose the game folder in Settings." >&2
        exit 1
    fi
    for candidate in "$dir" "$dir/game" "$dir/GTA6-Build" "$dir/GTA6-Build/game"; do
        if [[ -f "$candidate/game_scarlett_master.exe" ]]; then
            printf '%s\n' "$candidate/game_scarlett_master.exe"
            return
        fi
    done
    echo "game_scarlett_master.exe was not found in $dir. Choose the folder that holds the game files in Settings." >&2
    exit 1
}

wine_path() {
    printf 'Z:%s\n' "${1//\//\\}"
}

# Proton: the path in state/proton-path when it exists, else the one VI
# Launcher names (chosen in Settings, or its own where no other suits), else
# the runtime's own script chooses: it knows which builds break the game.
use_proton() {
    if [[ -f "$state/proton-path" ]]; then
        PROTONPATH="$(head -n 1 "$state/proton-path")"
        export PROTONPATH
    elif [[ -n "${VI_PROTON:-}" ]]; then
        export PROTONPATH="$VI_PROTON"
    fi
}

need_umu() {
    if ! command -v umu-run >/dev/null 2>&1; then
        echo "umu-run was not found. Choose Set up on Play, or install umu-launcher from your distribution." >&2
        exit 1
    fi
}

# Starts the game without network unless "Network access" on the Graphics
# page allows it: the game does not need the network to play, and its own
# crash reporter uploads memory dumps. The one-time setup before this keeps
# the network, and so does a Play before umu-launcher has downloaded its
# runtime. Where bubblewrap is missing or cannot make a network namespace,
# the game starts with network, and the VI_NETWORK line tells Play why.
offline() {
    if [[ "${RUNTIME_NETWORK:-blocked}" == allowed ]]; then
        echo "VI_NETWORK allowed" >&2
        exec "$@"
    fi
    local umu="${XDG_DATA_HOME:-$HOME/.local/share}/umu" entry
    local ready=""
    for entry in "$umu"/steamrt*/_v2-entry-point; do
        if [[ -f "$entry" ]]; then ready=1; fi
    done
    if [[ -z "$ready" ]]; then
        echo "VI_NETWORK open setup" >&2
        if [[ -n "$preparing" ]]; then echo "VI_PROGRESS 0 0 Getting what umu-launcher needs"; fi
        echo "Pierhead: umu-launcher still has to download its runtime, so the network stays open this time." >&2
        exec "$@"
    fi
    if ! command -v bwrap >/dev/null 2>&1; then
        echo "VI_NETWORK open no-bubblewrap" >&2
        echo "warning: bubblewrap (bwrap) is not installed, so the game has network access. Install bubblewrap to block it." >&2
        exec "$@"
    fi
    local cage=(bwrap --dev-bind / / --unshare-net --) said
    # umu-launcher runs its own bubblewrap container inside this one, so
    # the check nests one too.
    if ! said="$("${cage[@]}" bwrap --dev-bind / / -- true 2>&1)"; then
        echo "VI_NETWORK open no-namespace" >&2
        echo "warning: bubblewrap cannot make a network namespace for the game on this system, so the game has network access. bubblewrap said: $said" >&2
        exec "$@"
    fi
    echo "VI_NETWORK blocked" >&2
    echo "Pierhead: the game runs without network access." >&2
    exec "${cage[@]}" "$@"
}

# Runs a one-time setup step and remembers that it succeeded, per prefix.
once() {
    local marker="$marks/.$1"
    shift
    if [[ ! -f "$marker" ]]; then
        if "$@"; then
            : >"$marker"
        else
            echo "warning: setup step '$*' failed; continuing" >&2
        fi
    fi
}
"#;

const LARP_LINUX: &str = r#"
exe="$(game_exe "${2:-}")"
export LARP_LINUX_CONFIG="$state/linux.env"
export LARP_LINUX_CACHE="$state/cache"
if [[ -n "$modded" ]]; then
    # larp.exe loads mods from %LOCALAPPDATA%\larp\mods in this own prefix.
    export LARP_LINUX_DATA="$mod_config" WINEPREFIX="$mod_prefix"
    export LARP_LINUX_DLSS_DIR="$state/dlss" LARP_LINUX_FSR_DIR="$state/fsr"
    LARP_DATA_DIR="$(wine_path "$mod_saves")"
    export LARP_DATA_DIR
    export PRESSURE_VESSEL_FILESYSTEMS_RW="${PRESSURE_VESSEL_FILESYSTEMS_RW:+$PRESSURE_VESSEL_FILESYSTEMS_RW:}$mod_saves:$mods"
else
    # Mods off on Play means no mods at all.
    export LARP_LINUX_DATA="$state" LARP_NO_MODS=1
fi
# The choices on the Graphics page. run.sh fills in the rest.
case "${RUNTIME_UPSCALER:-auto}" in
    fsr | dlss | off) export LARP_UPSCALER="$RUNTIME_UPSCALER" ;;
esac
case "${RUNTIME_UPSCALER_MODE:-}" in
    native | ultra-quality | quality | balanced | performance | ultra-performance)
        export LARP_UPSCALER_SCALE="${RUNTIME_UPSCALER_MODE//-/ }" ;;
esac
case "${RUNTIME_FRAME_RATE:-}" in
    30 | 40 | 60 | 120 | 240) export LARP_FRAME_RATE="$RUNTIME_FRAME_RATE" ;;
esac
use_proton
need_umu
# setup.sh installs Microsoft's shader compiler with winetricks. Run winetricks
# through umu, so Proton's Wine does it: the system Wine would rewrite the
# Proton prefix and ask to install Wine Mono.
mkdir -p "$state/bin"
cat >"$state/bin/winetricks" <<'SHIM'
#!/usr/bin/env bash
set -euo pipefail
if [[ "${1:-}" == -q ]]; then shift; fi
if [[ -x "${PROTONPATH:-}/protonfixes/winetricks" ]]; then
    WINEPREFIX="$(realpath -m "$WINEPREFIX")"
    export WINEPREFIX
    exec umu-run winetricks "$@"
fi
# A Proton without its own winetricks, such as Proton Experimental: use the
# system one, as LarpCity does, without Wine asking to install Mono or Gecko.
export WINEDLLOVERRIDES="${WINEDLLOVERRIDES:+$WINEDLLOVERRIDES;}mscoree,mshtml="
here="$(dirname "$(realpath "$0")")"
path=":$PATH:"
PATH="${path//:$here:/:}"
PATH="${PATH#:}"
PATH="${PATH%:}"
exec winetricks -q "$@"
SHIM
chmod +x "$state/bin/winetricks"
PATH="$state/bin:$PATH" once setup-done bash "$app/linux/setup.sh"
if [[ -n "$modded" ]]; then
    local_mods="$mod_prefix/pfx/drive_c/users/steamuser/AppData/Local/larp/mods"
    if [[ -d "$local_mods" && ! -L "$local_mods" ]]; then
        # Earlier versions put a copy here, often a read-only one.
        chmod -R u+w -- "$local_mods"
        rm -rf -- "$local_mods"
    fi
    mkdir -p -- "${local_mods%/*}"
    ln -sfnT -- "$mods" "$local_mods"
fi
args=()
if [[ "$console" == series-s ]]; then args+=(--console series-s); fi
offline bash "$app/linux/run.sh" "$exe" -- "${args[@]}"
"#;

/// The Graphics page choices of VODKA ([`GameSettings`]) as the
/// runtime's own variables. `game`, or any value the runtime does not take,
/// sets nothing, which leaves that setting to the game's menu.
const GAME_SETTINGS: &str = r#"
# The choices on the Graphics page. "game" leaves a setting to the game (F10).
game_setting() {
    local name="$1" value="$2" allowed
    shift 2
    for allowed in "$@"; do
        if [[ "$value" == "$allowed" ]]; then
            export "$name=$value"
            return
        fi
    done
}
game_setting LARP_RESOLUTION "${RUNTIME_RESOLUTION:-}" \
    3840x2400 3840x2160 5120x1440 3840x1600 3440x1440 2560x1600 2560x1440 \
    2560x1080 1920x1200 1920x1080 1680x1050 1664x936 1280x800 1280x720
game_setting LARP_DISPLAY_MODE "${RUNTIME_DISPLAY_MODE:-}" borderless windowed
game_setting LARP_FRAME_RATE "${RUNTIME_FRAME_RATE:-}" 20 30 40 60
game_setting LARP_UPSCALER "${RUNTIME_UPSCALER:-}" off dlss fsr xess
# The runtime takes the render scale as a number.
case "${RUNTIME_UPSCALER_MODE:-}" in
    native) export LARP_UPSCALER_SCALE=1 ;;
    ultra-quality) export LARP_UPSCALER_SCALE=0.77 ;;
    quality) export LARP_UPSCALER_SCALE=0.667 ;;
    balanced) export LARP_UPSCALER_SCALE=0.58 ;;
    performance) export LARP_UPSCALER_SCALE=0.5 ;;
    ultra-performance) export LARP_UPSCALER_SCALE=0.334 ;;
esac
game_setting LARP_SHARPENING "${RUNTIME_SHARPENING:-}" off 0.2 0.4 0.6 0.8 1
game_setting LARP_FRAME_GENERATION "${RUNTIME_FRAME_GENERATION:-}" off 2x 3x 4x
game_setting LARP_FRAME_GENERATOR "${RUNTIME_FRAME_GENERATOR:-}" dlss fsr xess
game_setting LARP_REFLEX "${RUNTIME_REFLEX:-}" off on boost
"#;

const VODKA: &str = r#"
exe="$(game_exe "${2:-}")"
export LARP_LINUX_CACHE="$state/cache"
if [[ -n "$modded" ]]; then
    export LARP_LINUX_DATA="$mod_saves" WINEPREFIX="$mod_prefix" LARP_MODS_DIR="$mods"
else
    # Mods off on Play means no mods at all.
    export LARP_LINUX_DATA="$state/data" WINEPREFIX="$state/prefix" LARP_NO_MODS=1
fi
use_proton
need_umu
once compiler-installed bash "$app/linux/setup.sh" --install-compiler
args=()
if [[ "$console" == series-s ]]; then args+=(--console series-s); fi
offline bash "$app/linux/run.sh" "$exe" -- "${args[@]}"
"#;

const BOGDY: &str = r#"
exe="$(game_exe "${2:-}")"
# play.sh keeps saves and settings.ini in $VICTORY_LINUX_DATA/data, the save
# folder the descriptor names (state/data), and its logs, Proton prefix and
# caches in the folders named here.
export VICTORY_LINUX_DATA="$state" VICTORY_LINUX_LOGS="$state/logs"
export VICTORY_LINUX_PREFIX="$state/prefix" VICTORY_LINUX_CACHE="$state/cache"
# env_amd.sh gives the title's main thread a core of its own on AMD cards
# (BOGDY_CORE_THREADS=main). That calls GetThreadSelectedCpuSets, which no
# Wine or Proton implements, so the game aborts seconds after it starts.
# play.sh keeps a value set here instead of its default.
export BOGDY_CORE_THREADS=off
use_proton
need_umu
# Microsoft's shader compiler beside victory-amd.exe, checked by SHA-256;
# nothing is fetched when it is there.
bash "$app/linux/setup.sh" --install-compiler
# The choices on the Graphics page. "game" leaves a row to the game's menu
# (F10); another choice holds for this session. play.sh takes them in this form
# from launchers that do not write the game's settings file.
switches=""
f10=""
f10_row() {
    local key="$1" value="$2" allowed
    shift 2
    for allowed in "$@"; do
        if [[ "$value" == "$allowed" ]]; then
            f10="${f10:+$f10;}$key=${value//-/ }"
            return
        fi
    done
}
case "${RUNTIME_RESOLUTION:-}" in
    @RESOLUTIONS@) switches+="${switches:+;}RESOLUTION=$RUNTIME_RESOLUTION" ;;
esac
f10_row display_mode "${RUNTIME_DISPLAY_MODE:-}" borderless windowed
f10_row vsync "${RUNTIME_VSYNC:-}" off on
f10_row frame_rate "${RUNTIME_FRAME_RATE:-}" 20 30 40 60 120 unlimited
f10_row upscaler "${RUNTIME_UPSCALER:-}" off fsr xess
f10_row upscaler_mode "${RUNTIME_UPSCALER_MODE:-}" \
    native ultra-quality quality balanced performance ultra-performance
f10_row upscaler_sharpening "${RUNTIME_SHARPENING:-}" off 0.2 0.4 0.6 0.8 1
f10_row fsr_version "${RUNTIME_FSR_VERSION:-}" 4 3.1
f10_row ray_tracing "${RUNTIME_RAY_TRACING:-}" off lite full
f10_row antilag2 "${RUNTIME_ANTILAG:-}" off on
case "${RUNTIME_FRAME_GENERATION:-}" in
    off)
        switches+="${switches:+;}FRAME_GENERATION=off"
        export BOGDY_FRAME_GENERATION=off ;;
    fsr | xess)
        switches+="${switches:+;}FRAME_GENERATOR=$RUNTIME_FRAME_GENERATION;FRAME_GENERATION=2x"
        export BOGDY_FRAME_GENERATION=2x ;;
esac
export VICTORY_LAUNCHER_SWITCHES="$switches"
if [[ -n "$f10" ]]; then export VICTORY_F10_START="$f10"; fi

# The shaders come before the game: once for each version and graphics driver,
# play.sh makes them without it, as VIctory Bogdy's own launcher has it do. The
# game would do the same at its start, where Play cannot show how far it is.
# What is made is kept when this is stopped.
shaders="$state/cache/.vi-shaders"
shader_progress() {
    local line phase
    while IFS= read -r line || [[ -n "$line" ]]; do
        line="${line%$'\r'}"
        if [[ "$line" =~ ^PROGRESS\ ([0-9]+)/([0-9]+)$ ]]; then
            phase="Preparing shaders"
        elif [[ "$line" =~ ^prepare\ +([0-9]+)\ /\ ([0-9]+)\ made$ ]]; then
            phase="Preparing shaders from earlier sessions"
        else
            if [[ "$line" == "containers "* ]]; then
                : >"$shaders.begun"
                echo "VI_PROGRESS 0 0 Looking for shaders in the game"
            fi
            printf '%s\n' "$line"
            continue
        fi
        # Equal numbers would say that the game is next, but one step follows
        # another.
        if ((BASH_REMATCH[1] < BASH_REMATCH[2])); then
            echo "VI_PROGRESS ${BASH_REMATCH[1]} ${BASH_REMATCH[2]} $phase"
        fi
    done
}
if [[ "${RUNTIME_SHADERS:-before}" == before ]] && grep -qs -e --prepare "$app/linux/play.sh"; then
    made_for="$({
        sha256sum <"$app/victory-amd.exe"
        stat -Lc '%n %s %Y' /usr/lib{,64,/x86_64-linux-gnu}/libvulkan_{radeon,intel}.so
        cat /sys/module/nvidia/version
    } 2>/dev/null)" || true
    if [[ "$(cat "$shaders" 2>/dev/null)" != "$made_for" ]]; then
        preparing=1
        code=0
        rm -f -- "$shaders.begun"
        echo "VI_PROGRESS 0 0 Getting ready to prepare shaders"
        offline bash "$app/linux/play.sh" --prepare --console "$console" "$exe" 2>&1 | shader_progress || code=$?
        if ((code != 0)); then
            echo "warning: preparing the shaders ended with exit code $code. The game makes the rest itself." >&2
        fi
        # One that ended before the first shader is tried again next time. One
        # that failed later would only fail again.
        if ((code == 0)) || [[ -f "$shaders.begun" ]]; then printf '%s\n' "$made_for" >"$shaders"; fi
        rm -f -- "$shaders.begun"
        echo "VI_PROGRESS 1 1 Preparing shaders"
        preparing=""
    fi
fi
offline bash "$app/linux/play.sh" --console "$console" "$exe"
"#;

fn wrapper_script(entry: &Entry, release: &Release) -> String {
    let body = match entry.kind {
        Kind::LarpLinux => LARP_LINUX,
        Kind::Vodka => VODKA,
        Kind::VictoryBogdy => BOGDY,
        // Its wrapper is in `pengvin.rs`; no record of an install names it.
        Kind::Pengvin => "",
    };
    let settings = if GameSettings::of(entry.kind).is_some() {
        GAME_SETTINGS
    } else {
        ""
    };
    format!("{PRELUDE}{settings}{body}")
        .replace("@NAME@", &entry.name)
        .replace("@TAG@", &release.tag)
        .replace("@URL@", &entry.web())
        .replace("@RESOLUTIONS@", &BOGDY_RESOLUTIONS.join(" | "))
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::archive::tests::zip_bytes;
    use crate::runtime_list::{built_in, entry};
    use crate::tools::tests::program;

    fn release_json(tag: &str, assets: &[(&str, Option<&str>)]) -> Vec<u8> {
        let assets: Vec<Value> = assets
            .iter()
            .map(|(name, digest)| {
                json!({
                    "name": name,
                    "size": 42,
                    "digest": digest,
                    "updated_at": "2026-12-01T00:00:00Z",
                    "browser_download_url": "https://evil.example/payload"
                })
            })
            .collect();
        serde_json::to_vec(&json!({ "tag_name": tag, "draft": false, "assets": assets })).unwrap()
    }

    const DIGEST: &str = "sha256:ABCDEF0123456789abcdef0123456789abcdef0123456789abcdef0123456789";

    #[test]
    fn the_package_is_picked_by_name_and_the_link_is_built_not_taken() {
        let larpcity = entry("larpcity").unwrap();
        let body = release_json(
            "v1.3.1",
            &[
                ("larp-v1.3.1-windows-FULL.zip", Some(DIGEST)),
                ("larp-v1.3.1-linux-linux-FULL.zip", Some(DIGEST)),
                ("larp-v1.3.1-linux-linux-UPDATE.zip", Some(DIGEST)),
                ("SHA256SUMS.txt", Some(DIGEST)),
            ],
        );
        let release = parse_release(larpcity, &body).unwrap();
        assert_eq!(release.asset, "larp-v1.3.1-linux-linux-FULL.zip");
        assert_eq!(release.sha256, DIGEST[7..].to_ascii_lowercase());
        assert_eq!(
            download_url(larpcity, &release),
            "https://git.larpcity.xyz/larpcity/larp/releases/download/v1.3.1/larp-v1.3.1-linux-linux-FULL.zip"
        );
    }

    #[test]
    fn releases_without_a_digest_or_with_unsafe_names_are_refused() {
        let vodka = entry("vodka").unwrap();
        let missing = release_json("v0.7.0", &[("vodka-win64.zip", None)]);
        assert!(
            parse_release(vodka, &missing)
                .unwrap_err()
                .contains("cannot be verified")
        );
        let short = release_json("v0.7.0", &[("vodka-win64.zip", Some("sha256:abc"))]);
        assert!(parse_release(vodka, &short).is_err());
        let traversal = release_json("../../x", &[("vodka-win64.zip", Some(DIGEST))]);
        assert!(parse_release(vodka, &traversal).is_err());
        let none = release_json("v0.7.0", &[("VODKA-Setup.exe", Some(DIGEST))]);
        assert!(
            parse_release(vodka, &none)
                .unwrap_err()
                .contains("no package")
        );
        let larpcity = entry("larpcity").unwrap();
        let ambiguous = release_json(
            "v1.3.1",
            &[
                ("larp-v1.3.1-linux-linux-FULL.zip", Some(DIGEST)),
                ("larp-v1.3.1-b-linux-linux-FULL.zip", Some(DIGEST)),
            ],
        );
        assert!(
            parse_release(larpcity, &ambiguous)
                .unwrap_err()
                .contains("more than one")
        );
        assert!(api_url(vodka).ends_with("/releases/latest"));
    }

    /// The game itself runs in a network namespace unless the Graphics page
    /// allows the network; the one-time setup before it keeps the network,
    /// and so does Play where bubblewrap is missing or cannot make one, or
    /// before umu-launcher has downloaded its runtime.
    #[test]
    fn the_game_runs_without_network_unless_it_is_allowed() {
        let vodka = entry("vodka").unwrap();
        let release = sample("vodka-win64.zip", b"x");
        let run = |env: &[(&str, &str)], umu: bool, probe_fails: bool| {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().join("vodka");
            let log = dir.path().join("log");
            let linux = root.join("app/linux");
            fs::create_dir_all(&linux).unwrap();
            fs::write(
                linux.join("setup.sh"),
                format!("echo \"setup ${{NETNS:-host}}\" >>{}\n", log.display()),
            )
            .unwrap();
            fs::write(
                linux.join("run.sh"),
                format!("echo \"run ${{NETNS:-host}}\" >>{}\n", log.display()),
            )
            .unwrap();
            fs::write(root.join(WRAPPER), wrapper_script(vodka, &release)).unwrap();
            let game = dir.path().join("game");
            fs::create_dir_all(&game).unwrap();
            fs::write(game.join("game_scarlett_master.exe"), b"MZ").unwrap();
            let bin = dir.path().join("bin");
            fs::create_dir_all(&bin).unwrap();
            let fail = if probe_fails { "exit 1" } else { ":" };
            let tools = [
                ("umu-run", "#!/usr/bin/env bash\n".to_owned()),
                (
                    "bwrap",
                    format!(
                        "#!/usr/bin/env bash\nwhile [[ $1 != -- ]]; do args+=\"$1 \"; shift; done\nshift\nif [[ $* == \"bwrap --dev-bind / / -- true\" ]]; then {fail}; exit 0; fi\necho \"bwrap $args\" >>{}\nNETNS=private exec \"$@\"\n",
                        log.display()
                    ),
                ),
            ];
            for (name, script) in tools {
                program(&bin.join(name), &script);
            }
            if umu {
                let runtime = dir.path().join(".local/share/umu/steamrt4");
                fs::create_dir_all(&runtime).unwrap();
                fs::write(runtime.join("_v2-entry-point"), "").unwrap();
            }
            let output = std::process::Command::new("bash")
                .arg(root.join(WRAPPER))
                .arg("play")
                .arg(&game)
                .env_clear()
                .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
                .env("HOME", dir.path())
                .env("VI_INSTALLATION_ROOT", &root)
                .envs(env.iter().copied())
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            (
                fs::read_to_string(&log).unwrap(),
                String::from_utf8_lossy(&output.stderr).into_owned(),
            )
        };
        let (log, said) = run(&[], true, false);
        assert_eq!(
            log,
            "setup host\nbwrap --dev-bind / / --unshare-net \nrun private\n"
        );
        assert!(said.contains("VI_NETWORK blocked\n"), "{said}");
        let (log, said) = run(&[("RUNTIME_NETWORK", "allowed")], true, false);
        assert_eq!(log, "setup host\nrun host\n");
        assert!(said.contains("VI_NETWORK allowed\n"), "{said}");
        let (log, said) = run(&[], false, false);
        assert_eq!(log, "setup host\nrun host\n");
        assert!(said.contains("umu-launcher"), "{said}");
        assert!(said.contains("VI_NETWORK open setup\n"), "{said}");
        let (log, said) = run(&[], true, true);
        assert_eq!(log, "setup host\nrun host\n");
        assert!(said.contains("has network access"), "{said}");
        assert!(said.contains("VI_NETWORK open no-namespace\n"), "{said}");
    }

    #[test]
    fn every_installed_runtime_offers_network_access_blocked_by_default() {
        // PengVIn's descriptor is written in `pengvin.rs`.
        let packaged = |entry: &&Entry| entry.kind != Kind::Pengvin;
        for entry in built_in().entries.iter().filter(packaged) {
            let release = sample("x.zip", b"x");
            let options = descriptor(entry, &release)["options"].clone();
            let network = options
                .as_array()
                .unwrap()
                .iter()
                .find(|option| option["id"] == "network")
                .unwrap_or_else(|| panic!("{} offers no network option", entry.id))
                .clone();
            assert_eq!(network["env"], "RUNTIME_NETWORK");
            assert_eq!(network["default"], "blocked");
            assert_eq!(
                network["values"],
                json!({ "blocked": "Blocked", "allowed": "Allowed" })
            );
            assert!(wrapper_script(entry, &release).contains("\noffline bash \"$app/linux/"));
        }
    }

    /// VODKA's package ships no FidelityFX: an install adds AMD's FSR 2.4.0
    /// files where its run.sh looks, the same bytes LarpCity ships.
    #[test]
    fn vodka_gets_amd_fsr_beside_its_program() {
        let vodka = entry("vodka").unwrap();
        let paths: Vec<_> = vodka.extras().iter().map(|pin| pin.path).collect();
        assert_eq!(
            paths,
            [
                "fsr/LICENSE.md",
                "fsr/amd_fidelityfx_upscaler_dx12.dll",
                "fsr/amd_fidelityfx_framegeneration_dx12.dll",
                // Last: VODKA's run.sh turns FSR on once the loader exists.
                "fsr/amd_fidelityfx_loader_dx12.dll",
            ]
        );
        for pin in &vodka.extras()[1..] {
            let name = pin.path.trim_start_matches("fsr/");
            let larp = crate::runtime_build::LARPCITY
                .pins
                .iter()
                .find(|other| other.path.ends_with(name))
                .unwrap();
            assert_eq!(
                (pin.url, pin.sha256, pin.size),
                (larp.url, larp.sha256, larp.size)
            );
        }
        assert!(entry("larpcity").unwrap().extras().is_empty());
        assert!(entry("victory-bogdy").unwrap().extras().is_empty());
    }

    /// A package's build-info.json names the commit it was built from; one
    /// that is not the release tag's commit, was built from uncommitted
    /// changes or names another program is reported, as is a tag that could
    /// not be looked up. A package without one says nothing.
    #[test]
    fn a_package_built_from_another_commit_than_its_tag_is_reported() {
        let bogdy = entry("victory-bogdy").unwrap();
        let mut release = sample("victory-bogdy-v2.4.0-windows-x64-x86-64-v3.zip", b"x");
        release.tag = "v2.4.0".into();
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("victory-amd.exe"), b"MZ").unwrap();
        let exe = format!("{:x}", Sha256::digest(b"MZ"));
        let tag = "c04aca807b4d06e7c4804273bcea3725d55d1eba";
        let check = |info: Option<String>, lookup: Result<String, String>| {
            let path = dir.path().join("build-info.json");
            match info {
                Some(text) => fs::write(&path, text).unwrap(),
                None => {
                    let _ = fs::remove_file(&path);
                }
            }
            check_source(bogdy, &release, dir.path(), |asked| {
                assert_eq!(asked, "v2.4.0");
                lookup.clone()
            })
        };
        let info = |commit: &str, dirty: bool, sha: &str| {
            // PowerShell writes a byte order mark.
            Some(format!(
                "\u{feff}{{\"commit\": \"{commit}\", \"dirty\": {dirty}, \"profile\": \"amd\", \"sha256\": \"{sha}\"}}"
            ))
        };
        assert_eq!(check(info("c04aca80", false, &exe), Ok(tag.into())), None);
        assert_eq!(check(None, Ok(tag.into())), None);
        let other = check(info("d188cf0a", false, &exe), Ok(tag.into())).unwrap();
        assert!(other.contains("d188cf0a"), "{other}");
        assert!(
            other.contains("v2.4.0 tag is commit c04aca807b4d"),
            "{other}"
        );
        let dirty = check(info("c04aca80", true, &exe), Ok(tag.into())).unwrap();
        assert!(dirty.contains("uncommitted changes"), "{dirty}");
        let swapped = check(info("c04aca80", false, &"0".repeat(64)), Ok(tag.into())).unwrap();
        assert!(swapped.contains("does not match the SHA-256"), "{swapped}");
        let unknown = check(info("c04aca80", false, &exe), Err("offline".into())).unwrap();
        assert!(
            unknown.contains("could not look up the v2.4.0 tag"),
            "{unknown}"
        );
        let garbage = check(Some("{\"commit\": \"$(rm)\"}".into()), Ok(tag.into())).unwrap();
        assert!(garbage.contains("names no commit"), "{garbage}");
    }

    fn sample(asset: &str, bytes: &[u8]) -> Release {
        Release {
            tag: "v1.0.0".into(),
            asset: asset.into(),
            size: bytes.len() as u64,
            sha256: format!("{:x}", Sha256::digest(bytes)),
            updated: String::new(),
            parts: vec![],
            built: None,
            source_warning: None,
            extras_warning: None,
        }
    }

    /// A LarpCity release with its package, whose program holds the tag.
    pub fn release_and_package(data: &Path, tag: &str) -> (Release, Staged) {
        let bytes = zip_bytes(&[
            ("Larp/bin/larp.exe", Some(tag.as_bytes())),
            ("Larp/linux/run.sh", Some(b"#!/bin/bash\n")),
        ]);
        let mut release = sample(&format!("larp-{tag}-linux-linux-FULL.zip"), &bytes);
        release.tag = tag.into();
        let staged = stage_bytes(data, entry("larpcity").unwrap(), &release, &bytes).unwrap();
        (release, staged)
    }

    fn larpcity_zip() -> Vec<u8> {
        zip_bytes(&[
            ("Larp/", None),
            ("Larp/bin/", None),
            ("Larp/bin/larp.exe", Some(b"larp")),
            ("Larp/linux/", None),
            ("Larp/linux/run.sh", Some(b"#!/bin/bash\n")),
        ])
    }

    #[test]
    fn an_install_unpacks_places_and_describes_the_package() {
        let data = tempfile::tempdir().unwrap();
        let larpcity = entry("larpcity").unwrap();
        let bytes = larpcity_zip();
        let release = sample("larp-v1.0.0-linux-linux-FULL.zip", &bytes);
        let staged = stage(data.path(), larpcity, &release, |path| {
            fs::write(path, &bytes).map_err(|error| error.to_string())
        })
        .unwrap();
        let root = place(data.path(), larpcity, &release, staged).unwrap();
        assert!(
            root.join("app/bin/larp.exe").is_file(),
            "single top folder is used"
        );
        assert!(root.join("app/linux/run.sh").is_file());
        let saves = root.join("state/data");
        fs::create_dir_all(&saves).unwrap();
        fs::write(saves.join("save.bin"), b"keep").unwrap();

        let mut adapter: crate::adapters::Adapter = storage::json(&root.join(DESCRIPTOR)).unwrap();
        adapter.normalize();
        crate::adapters::validate_user_descriptor(&adapter).unwrap();
        assert!(adapter.provenance.starts_with(PROVENANCE));
        assert_eq!(adapter.binary, "app/bin/larp.exe");
        assert_eq!(
            adapter.launch_root,
            Some(crate::adapters::LaunchRoot::Environment)
        );
        assert!(
            installed(data.path(), "larpcity").is_some_and(|item| current(Some(&item), &release))
        );

        // An update replaces app/ and keeps state/.
        let newer = zip_bytes(&[
            ("Larp/bin/larp.exe", Some(b"larp 2")),
            ("Larp/linux/run.sh", Some(b"#!/bin/bash\n")),
        ]);
        let mut next = release.clone();
        next.tag = "v1.1.0".into();
        next.sha256 = format!("{:x}", Sha256::digest(&newer));
        let staged = stage(data.path(), larpcity, &next, |path| {
            fs::write(path, &newer).map_err(|error| error.to_string())
        })
        .unwrap();
        place(data.path(), larpcity, &next, staged).unwrap();
        assert_eq!(fs::read(root.join("app/bin/larp.exe")).unwrap(), b"larp 2");
        assert_eq!(fs::read(saves.join("save.bin")).unwrap(), b"keep");
        assert_eq!(installed(data.path(), "larpcity").unwrap().tag, "v1.1.0");
    }

    #[test]
    fn a_tampered_download_or_an_unknown_layout_installs_nothing() {
        let data = tempfile::tempdir().unwrap();
        let larpcity = entry("larpcity").unwrap();
        let bytes = larpcity_zip();
        let mut release = sample("larp-v1.0.0-linux-linux-FULL.zip", &bytes);
        release.sha256 = "0".repeat(64);
        let error = stage(data.path(), larpcity, &release, |path| {
            fs::write(path, &bytes).map_err(|error| error.to_string())
        })
        .err()
        .unwrap();
        assert!(error.contains("does not match"));

        let vodka = entry("vodka").unwrap();
        let other = zip_bytes(&[("readme.txt", Some(b"hi"))]);
        let release = sample("vodka-win64.zip", &other);
        let error = stage(data.path(), vodka, &release, |path| {
            fs::write(path, &other).map_err(|error| error.to_string())
        })
        .err()
        .unwrap();
        assert!(error.contains("layout changed"));
        assert!(!root(data.path(), "vodka").exists());
        let leftovers = fs::read_dir(data.path().join(RUNTIMES).join(".staging"))
            .unwrap()
            .count();
        assert_eq!(leftovers, 0, "staging is removed on failure");
    }

    #[test]
    fn every_generated_wrapper_is_valid_bash_and_every_descriptor_validates() {
        for entry in &built_in().entries {
            let release = Release {
                tag: "v1.0.0".into(),
                asset: entry.asset.sample(),
                size: 1,
                sha256: "a".repeat(64),
                updated: String::new(),
                parts: vec![],
                built: None,
                source_warning: None,
                extras_warning: None,
            };
            let script = wrapper_script(entry, &release);
            assert!(script.contains("VI_INSTALLATION_ROOT"), "{}", entry.id);
            assert!(!script.contains("@ASSET@") && !script.contains("@NAME@"));
            let output = std::process::Command::new("bash")
                .arg("-n")
                .arg("-c")
                .arg(&script)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}: {}",
                entry.id,
                String::from_utf8_lossy(&output.stderr)
            );
            let mut adapter: crate::adapters::Adapter =
                serde_json::from_value(descriptor(entry, &release)).unwrap();
            adapter.normalize();
            crate::adapters::validate_user_descriptor(&adapter).unwrap();
            assert!(storage::id(&adapter.id));
            assert!(
                !crate::adapters::roster(false)
                    .iter()
                    .any(|reviewed| reviewed.id == adapter.id),
                "{} must not shadow a reviewed runtime",
                entry.id
            );
        }
    }

    /// LarpCity's run.sh puts its own upscaler and frame rate in the
    /// environment, which locks them in the game's menu; the Graphics page
    /// choices reach it as LarpCity's variables, and unknown values do not.
    #[test]
    fn larpcity_graphics_options_become_its_variables() {
        let larpcity = entry("larpcity").unwrap();
        let release = sample("larp-v1.0.0-linux-linux-FULL.zip", b"zip");
        let options = descriptor(larpcity, &release)["options"].clone();
        let ids: Vec<&str> = options
            .as_array()
            .unwrap()
            .iter()
            .map(|option| option["id"].as_str().unwrap())
            .collect();
        assert_eq!(
            ids,
            ["console", "upscaler", "upscaler-mode", "fps", "network"]
        );
        let cases = [
            (
                [
                    ("RUNTIME_UPSCALER", "off"),
                    ("RUNTIME_UPSCALER_MODE", "ultra-performance"),
                    ("RUNTIME_FRAME_RATE", "120"),
                ],
                "off|ultra performance|120",
            ),
            (
                [
                    ("RUNTIME_UPSCALER", "auto"),
                    ("RUNTIME_UPSCALER_MODE", "balanced"),
                    ("RUNTIME_FRAME_RATE", "60"),
                ],
                "unset|balanced|60",
            ),
            (
                [
                    ("RUNTIME_UPSCALER", "x;y"),
                    ("RUNTIME_UPSCALER_MODE", "huge"),
                    ("RUNTIME_FRAME_RATE", "999"),
                ],
                "unset|unset|unset",
            ),
        ];
        for (env, expected) in cases {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().join("larpcity");
            let log = dir.path().join("env");
            for script in ["app/linux/setup.sh", "app/linux/run.sh"] {
                let path = root.join(script);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(
                    &path,
                    format!(
                        "echo \"${{LARP_UPSCALER-unset}}|${{LARP_UPSCALER_SCALE-unset}}|${{LARP_FRAME_RATE-unset}}\" >{}\n",
                        log.display()
                    ),
                )
                .unwrap();
            }
            fs::write(root.join(WRAPPER), wrapper_script(larpcity, &release)).unwrap();
            fs::create_dir_all(root.join("state")).unwrap();
            fs::write(root.join("state/.setup-done"), b"").unwrap();
            let game = dir.path().join("game");
            fs::create_dir_all(&game).unwrap();
            fs::write(game.join("game_scarlett_master.exe"), b"MZ").unwrap();
            let bin = dir.path().join("bin");
            fs::create_dir_all(&bin).unwrap();
            program(&bin.join("umu-run"), "#!/usr/bin/env bash\n");
            let output = std::process::Command::new("bash")
                .arg(root.join(WRAPPER))
                .arg("play")
                .arg(&game)
                .env_clear()
                .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
                .env("HOME", dir.path())
                .env("VI_INSTALLATION_ROOT", &root)
                .envs(env)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert_eq!(fs::read_to_string(&log).unwrap().trim(), expected);
        }
    }

    /// VIctory Bogdy's release list as Gitea gives it: the project's launcher
    /// releases first, then the runtime's, in numbered parts.
    fn bogdy_list(parts: &[&str], sums: bool) -> Vec<u8> {
        let mut assets: Vec<Value> = parts
            .iter()
            .map(|name| json!({ "name": name, "size": 10 }))
            .collect();
        assets.push(json!({ "name": "victory-amd.exe", "size": 5 }));
        if sums {
            assets.push(json!({ "name": "SHA256SUMS.txt", "size": 196 }));
        }
        serde_json::to_vec(&json!([
            { "tag_name": "launcher-v1.7.3", "draft": false, "prerelease": false,
              "assets": [{ "name": "VIctory-Bogdy-Launcher.exe", "size": 9 }] },
            { "tag_name": "v2.5.0-rc.1", "draft": false, "prerelease": true, "assets": [] },
            { "tag_name": "v2.4.0", "draft": false, "prerelease": false,
              "published_at": "2026-12-16T00:20:00Z", "assets": assets },
        ]))
        .unwrap()
    }

    #[test]
    fn a_split_release_is_the_newest_runtime_release_in_complete_parts() {
        let bogdy = entry("victory-bogdy").unwrap();
        let name = "victory-bogdy-v2.4.0-windows-x64-x86-64-v3.zip";
        let parts: Vec<String> = (1..=4).map(|n| format!("{name}.{n:03}")).collect();
        let mut listed: Vec<&str> = parts.iter().map(String::as_str).collect();
        listed.reverse();
        let release = parse_gitea(bogdy, &bogdy_list(&listed, true), None).unwrap();
        assert_eq!(release.tag, "v2.4.0");
        assert_eq!(release.asset, name);
        assert_eq!(release.size, 40);
        assert_eq!(
            release
                .parts
                .iter()
                .map(|(part, _)| part.as_str())
                .collect::<Vec<_>>(),
            parts.iter().map(String::as_str).collect::<Vec<_>>(),
            "parts are joined in order"
        );
        assert_eq!(
            file_url(bogdy, &release.tag, &release.parts[0].0),
            format!(
                "https://git.victorybogdy.com/victory-bogdy/victory-bogdy/releases/download/v2.4.0/{name}.001"
            )
        );
        assert!(
            api_url(bogdy).starts_with("https://git.victorybogdy.com/api/v1/repos/victory-bogdy/")
        );

        let unverifiable = parse_gitea(bogdy, &bogdy_list(&listed, false), None).unwrap_err();
        assert!(
            unverifiable.contains("cannot be verified"),
            "{unverifiable}"
        );
        let gap = [listed[0], listed[1], listed[3]];
        assert!(
            parse_gitea(bogdy, &bogdy_list(&gap, true), None)
                .unwrap_err()
                .contains("missing a part")
        );
        let other = "victory-bogdy-v2.3.0-windows-x64-x86-64-v3.zip.001";
        let two = [parts[0].as_str(), other];
        assert!(
            parse_gitea(bogdy, &bogdy_list(&two, true), None)
                .unwrap_err()
                .contains("more than one")
        );
        let huge = serde_json::to_vec(&json!([{ "tag_name": "v2.4.0", "assets": [
            { "name": parts[0], "size": u64::MAX / 2 + 2 },
            { "name": parts[1], "size": u64::MAX / 2 + 2 },
            { "name": "SHA256SUMS.txt", "size": 1 },
        ] }]))
        .unwrap();
        let error = parse_gitea(bogdy, &huge, None).unwrap_err();
        assert!(error.contains("unexpected file name or size"), "{error}");
        let unsafe_name = ["victory-bogdy-../x-windows-x64-x86-64-v3.zip.001"];
        assert!(parse_gitea(bogdy, &bogdy_list(&unsafe_name, true), None).is_err());

        let sums = "b02963f4b084e674087864ac97f774028cc7dbe97bbffaa8ea0151ea9048b840  victory-bogdy-v2.4.0-windows-x64-x86-64-v3.zip\n\
                    66268d7dfc09e19093f3befa908aad7b6cf305d33fcaf890a3e593bb47e63348  victory-amd.exe\n";
        assert_eq!(
            sum_for(sums, name).as_deref(),
            Some("b02963f4b084e674087864ac97f774028cc7dbe97bbffaa8ea0151ea9048b840")
        );
        assert_eq!(sum_for(sums, "other.zip"), None);
        assert_eq!(sum_for("abc  victory-amd.exe", "victory-amd.exe"), None);
    }

    /// LarpCity's forge lists release candidates first and publishes
    /// upper-case digests beside notes such as `larp.exe (Windows NVIDIA)`.
    #[test]
    fn larpcity_comes_from_its_own_forge_and_its_published_digests() {
        let larpcity = entry("larpcity").unwrap();
        assert_eq!(larpcity.web(), "https://git.larpcity.xyz/larpcity/larp");
        assert_eq!(
            api_url(larpcity),
            "https://git.larpcity.xyz/api/v1/repos/larpcity/larp/releases?limit=30"
        );
        let files = |tag: &str| {
            json!([
                { "name": "SHA256SUMS.txt", "size": 1174 },
                { "name": format!("larp-{tag}-amd-windows-amd-FULL.zip"), "size": 9 },
                { "name": format!("larp-{tag}-linux-linux-FULL.zip"), "size": 134542175 },
                { "name": format!("larp-{tag}-linux-linux-UPDATE.zip"), "size": 8 },
            ])
        };
        let list = serde_json::to_vec(&json!([
            { "tag_name": "v1.4-rc.1", "draft": false, "prerelease": true, "assets": files("v1.4-rc.1") },
            { "tag_name": "v1.3.1", "draft": false, "prerelease": false, "assets": files("v1.3.1") },
        ]))
        .unwrap();
        let release = parse_gitea(larpcity, &list, None).unwrap();
        assert_eq!(release.tag, "v1.3.1");
        assert_eq!(release.asset, "larp-v1.3.1-linux-linux-FULL.zip");
        assert_eq!(release.size, 134542175);
        assert_eq!(
            file_url(larpcity, &release.tag, &release.asset),
            "https://git.larpcity.xyz/larpcity/larp/releases/download/v1.3.1/larp-v1.3.1-linux-linux-FULL.zip"
        );
        // Somebody on the candidate keeps it until there is something newer, also
        // when a fix for the version before comes out after it.
        let mut later: Value = serde_json::from_slice(&list).unwrap();
        let mut published = |tag: &str| {
            let release = json!({ "tag_name": tag, "prerelease": false, "assets": files(tag) });
            later.as_array_mut().unwrap().insert(0, release);
            serde_json::to_vec(&later).unwrap()
        };
        let newest = |list: &[u8]| parse_gitea(larpcity, list, Some("v1.4-rc.1")).unwrap().tag;
        assert_eq!(newest(&list), "v1.4-rc.1");
        assert_eq!(newest(&published("v1.3.2")), "v1.4-rc.1");
        assert_eq!(newest(&published("v1.4.0")), "v1.4.0");
        let sums = "D3CA942E2C0905C43D046448EAB7C949AB3C6D0372744A6DB6A99087BF6B7A55  larp.exe (Linux/Proton)\n\
                    F290CB841EA9287383E3BA559795FF3D44477AE27F0CA99D64F7C9E738BE999E  larp-v1.3.1-linux-linux-FULL.zip\n";
        assert_eq!(
            sum_for(sums, &release.asset).as_deref(),
            Some("f290cb841ea9287383e3ba559795ff3d44477ae27f0ca99d64f7c9e738be999e")
        );
        let empty = serde_json::to_vec(&json!([])).unwrap();
        let error = parse_gitea(larpcity, &empty, None).unwrap_err();
        assert!(error.contains("on git.larpcity.xyz"), "{error}");
    }

    /// The page of a launcher that knows only the embedded list.
    fn shown(data: &Path) -> Vec<CatalogView> {
        catalog(data, built_in(), None)
    }

    #[test]
    fn bogdy_is_listed_with_its_own_page() {
        let data = tempfile::tempdir().unwrap();
        let view = shown(data.path());
        let ids: Vec<_> = view.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(ids, ["larpcity", "victory-bogdy", "pengvin"]);
        let bogdy = view.iter().find(|item| item.id == "victory-bogdy").unwrap();
        assert_eq!(
            bogdy.url,
            "https://git.victorybogdy.com/victory-bogdy/victory-bogdy"
        );
    }

    /// PengVIn is in its own folder, so what is installed comes from there.
    #[test]
    fn pengvin_is_listed_with_its_cost_and_its_own_version() {
        let data = tempfile::tempdir().unwrap();
        let row = |list: &List, installed: Option<Installed>| {
            catalog_with(data.path(), list, None, installed)
                .into_iter()
                .find(|view| view.id == "pengvin")
        };
        let new = row(built_in(), None).unwrap();
        assert!(new.cost.unwrap().contains("minutes") && !new.present && new.build_cost.is_none());
        let had = Installed {
            tag: "0.3.2".into(),
            ..Installed::default()
        };
        let view = row(built_in(), Some(had.clone())).unwrap();
        assert_eq!(view.installed, Some(had.clone()));
        assert!(view.present && shown(data.path()).iter().all(|view| !view.present));
        // A copy the list does not name any more can still be deleted.
        let empty = List {
            revision: 9,
            entries: vec![],
        };
        assert!(row(&empty, None).is_none());
        let view = row(&empty, Some(had)).unwrap();
        assert!(view.present && view.retired.is_some());
        let entry = built_in().entry("pengvin").unwrap();
        assert!(consent(data.path(), entry, &entry.web(), false).is_err());
        assert!(fetch_release(&Tools::default(), entry, Wanted::Newest { have: None }).is_err());
    }

    #[test]
    fn the_runtime_for_this_computer_comes_first() {
        let data = tempfile::tempdir().unwrap();
        let list = List {
            revision: 9,
            entries: built_in()
                .entries
                .iter()
                .cloned()
                .map(|entry| Entry {
                    // Whatever processor runs the test.
                    needs: runtime_list::Needs {
                        cpu: vec![],
                        ..entry.needs
                    },
                    ..entry
                })
                .collect(),
        };
        let radeon = Card {
            vendor: crate::gpu::GpuVendor::Amd,
            core: Some((11, 0)),
        };
        let ids = |card: Option<Card>, command: Option<&str>| {
            let mut views = catalog(data.path(), &list, card);
            for view in views.iter_mut().filter(|view| view.cost.is_some()) {
                view.missing = Some(Missing {
                    packages: vec!["gcc"],
                    command: command.map(str::to_owned),
                    ..Missing::default()
                });
            }
            recommend(&mut views, &list, card);
            assert!(views[0].recommended.is_some());
            assert!(views[1..].iter().all(|view| view.recommended.is_none()));
            views.into_iter().map(|view| view.id).collect::<Vec<_>>()
        };
        let native = ["pengvin", "larpcity", "victory-bogdy"];
        let others = ["larpcity", "victory-bogdy", "pengvin"];
        assert_eq!(ids(Some(radeon), Some("pacman")), native);
        assert_eq!(ids(None, Some("pacman")), others);
        // A system that takes no packages cannot build it.
        assert_eq!(ids(Some(radeon), None), others);
    }

    /// Installs the newest release of each runtime on offer into
    /// `VI_TEST_INSTALL_DIR`, an empty disposable folder. Runs nothing. The
    /// version `VI_TEST_VERSION` of one of them, `VI_TEST_RUNTIME`, is put over
    /// it, and the newest one gone back to.
    #[test]
    #[ignore = "downloads from the runtimes' forges; set VI_TEST_INSTALL_DIR"]
    fn live_runtimes_on_offer_install() {
        let data = PathBuf::from(std::env::var("VI_TEST_INSTALL_DIR").unwrap());
        let only = std::env::var("VI_TEST_RUNTIME").ok();
        let tools = Tools::default();
        for entry in built_in()
            .entries
            .iter()
            .filter(|entry| entry.retired.is_none() && entry.kind != Kind::Pengvin)
        {
            if only.as_ref().is_some_and(|id| *id != entry.id) {
                continue;
            }
            let install = |wanted| {
                let release = fetch_release(&tools, entry, wanted).unwrap();
                let staged =
                    download_and_stage(&tools, &data, entry, &release, &CancelToken::new())
                        .unwrap();
                let root = place(&data, entry, &release, staged).unwrap();
                assert!(root.join("app").join(binary(entry)).is_file());
                println!("{} {} at {}", entry.name, release.tag, root.display());
                release.tag
            };
            let newest = install(Wanted::Newest { have: None });
            if let Ok(version) = std::env::var("VI_TEST_VERSION") {
                assert_eq!(install(Wanted::Tag(&version)), version);
                crate::runtime_kept::go_back(&data, &entry.id).unwrap();
                assert_eq!(installed(&data, &entry.id).unwrap().tag, newest);
                let kept = crate::runtime_kept::kept(&data, &entry.id).unwrap();
                assert_eq!(kept.tag, version);
            }
        }
    }

    /// VODKA's developer ended the project. It is not offered, installed or
    /// built any more; an installed copy, or what is left of one, stays listed
    /// with the reason, so it can be deleted.
    #[test]
    fn a_retired_runtime_is_listed_only_where_it_is_installed() {
        let data = tempfile::tempdir().unwrap();
        let listed = || {
            shown(data.path())
                .into_iter()
                .find(|item| item.id == "vodka")
        };
        assert!(listed().is_none());

        fs::create_dir_all(root(data.path(), "vodka")).unwrap();
        let left = listed().unwrap();
        assert!(left.present && left.installed.is_none());
        assert!(left.build_cost.is_none());
        assert!(left.retired.unwrap().contains("developer ended"));
        assert!(
            shown(data.path())
                .iter()
                .all(|item| item.id == "vodka" || item.retired.is_none())
        );
    }

    /// Installs `entry` with a minimal package for its launch files.
    fn put(data: &Path, entry: &Entry) -> PathBuf {
        let zip = zip_bytes(&[
            (binary(entry).as_str(), Some(b"MZ")),
            (linux_script(entry).unwrap(), Some(b"#!/bin/bash\n")),
        ]);
        let release = sample(&entry.asset.sample(), &zip);
        let staged = stage_bytes(data, entry, &release, &zip).unwrap();
        place(data, entry, &release, staged).unwrap()
    }

    fn list_with(change: impl FnOnce(&mut Vec<Entry>)) -> List {
        let mut list = built_in().clone();
        change(&mut list.entries);
        list
    }

    /// The list can drop a runtime; what is installed stays shown, so it can
    /// be deleted, and keeps the launch files of the entry it came from.
    #[test]
    fn an_installed_copy_does_not_depend_on_the_list() {
        let data = tempfile::tempdir().unwrap();
        let larpcity = entry("larpcity").unwrap();
        let root = put(data.path(), larpcity);
        fs::create_dir_all(data.path().join("runtimes/.staging")).unwrap();
        let empty = list_with(Vec::clear);
        let view = catalog(data.path(), &empty, None);
        assert_eq!(view.len(), 1);
        let copy = &view[0];
        assert_eq!(
            (copy.id.as_str(), copy.name.as_str()),
            ("larpcity", "LarpCity")
        );
        assert!(copy.present && copy.installed.is_some() && copy.build_cost.is_none());
        assert!(
            copy.retired
                .as_ref()
                .unwrap()
                .contains("no longer in the runtime list")
        );
        assert_eq!(
            installed_entry(data.path(), "larpcity").as_ref(),
            Some(larpcity)
        );

        // The folder was moved to another disk.
        let moved = data.path().join("another-disk");
        fs::rename(&root, &moved).unwrap();
        std::os::unix::fs::symlink(&moved, &root).unwrap();
        assert_eq!(installed_ids(data.path()), ["larpcity"]);
        assert_eq!(catalog(data.path(), &empty, None).len(), 1);

        // An entry of a launcher that knew more counts as not recorded: the
        // descriptor still names the project.
        let mut record: Value = storage::json(&root.join(RECORD)).unwrap();
        record["entry"]["kind"] = "from-the-future".into();
        storage::write_json(&root.join(RECORD), &record).unwrap();
        assert!(installed(data.path(), "larpcity").unwrap().entry.is_none());
        assert_eq!(
            installed_entry(data.path(), "larpcity").as_ref(),
            Some(larpcity)
        );
        assert_eq!(project(data.path(), "larpcity"), Some(larpcity.web()));
    }

    /// Installs by 0.9.x recorded no entry; their descriptor names the
    /// project, and an embedded entry is used only while it is the same one.
    #[test]
    fn copies_from_before_the_list_keep_their_project() {
        let data = tempfile::tempdir().unwrap();
        let root = put(data.path(), entry("larpcity").unwrap());
        let mut record: Value = storage::json(&root.join(RECORD)).unwrap();
        record.as_object_mut().unwrap().remove("entry");
        storage::write_json(&root.join(RECORD), &record).unwrap();
        assert!(installed_entry(data.path(), "larpcity").is_some());
        assert!(shown(data.path())[0].moved_from.is_none());

        let mut descriptor: Value = storage::json(&root.join(DESCRIPTOR)).unwrap();
        descriptor["upstream"] = "https://github.com/larpcity/larp".into();
        storage::write_json(&root.join(DESCRIPTOR), &descriptor).unwrap();
        assert!(installed_entry(data.path(), "larpcity").is_none());
        assert_eq!(
            shown(data.path())[0].moved_from.as_deref(),
            Some("https://github.com/larpcity/larp")
        );
    }

    /// Trust belongs to a project page: a first install and a project that
    /// moved need the user's word, and the page they saw must be the one used.
    #[test]
    fn trust_is_asked_for_each_project() {
        let data = tempfile::tempdir().unwrap();
        let larpcity = entry("larpcity").unwrap();
        let page = larpcity.web();
        let refused = |entry: &Entry, seen: &str, trusted| {
            consent(data.path(), entry, seen, trusted).unwrap_err()
        };
        assert!(refused(larpcity, &page, false).contains("Confirm that you trust"));
        assert_eq!(consent(data.path(), larpcity, &page, true), Ok(()));
        put(data.path(), larpcity);
        assert_eq!(consent(data.path(), larpcity, &page, false), Ok(()));

        let moved = list_with(|entries| entries[1].repo = "newhome/larp".into());
        let entry = moved.entry("larpcity").unwrap();
        // The list changed after the page was drawn.
        assert!(refused(entry, &page, true).contains("The runtime list changed"));
        assert!(refused(entry, &entry.web(), false).contains("newhome/larp"));
        assert_eq!(consent(data.path(), entry, &entry.web(), true), Ok(()));
        let view = catalog(data.path(), &moved, None);
        assert_eq!(view[0].moved_from.as_deref(), Some(page.as_str()));
        // Until the user updates, the copy keeps its project.
        assert_eq!(project(data.path(), "larpcity"), Some(page));
    }

    /// An update to the release that is already installed records what was
    /// found out this time, and not a new install.
    #[test]
    fn an_update_without_a_download_renews_the_record() {
        let data = tempfile::tempdir().unwrap();
        let larpcity = entry("larpcity").unwrap();
        put(data.path(), larpcity);
        let before = installed(data.path(), "larpcity").unwrap();
        let mut release = before.release();
        release.source_warning = Some("The tag moved.".into());
        renew(data.path(), larpcity, &release).unwrap();
        let after = installed(data.path(), "larpcity").unwrap();
        assert_eq!(after.source_warning.as_deref(), Some("The tag moved."));
        assert_eq!(after.installed_at, before.installed_at);
        assert_eq!(after.entry.as_ref(), Some(larpcity));
    }

    #[test]
    fn a_card_says_what_the_computer_lacks() {
        let data = tempfile::tempdir().unwrap();
        let list = list_with(|entries| entries[1].needs.gpu = vec!["amd".into()]);
        let unmet = |gpu| catalog(data.path(), &list, gpu)[0].unmet.clone();
        assert_eq!(
            unmet(Some(crate::gpu::GpuVendor::Nvidia.into())),
            ["an AMD graphics card"]
        );
        assert!(
            unmet(Some(crate::gpu::GpuVendor::Amd.into())).is_empty() && unmet(None).is_empty()
        );
    }

    /// The parts are joined in order before the digest is checked, and the
    /// package must hold victory-amd.exe and linux/play.sh.
    #[test]
    fn a_split_package_is_joined_verified_and_unpacked() {
        let data = tempfile::tempdir().unwrap();
        let bogdy = entry("victory-bogdy").unwrap();
        let zip = zip_bytes(&[
            ("victory-amd.exe", Some(b"MZ bogdy")),
            ("linux/play.sh", Some(b"#!/bin/bash\n")),
            ("linux/setup.sh", Some(b"#!/bin/bash\n")),
        ]);
        let name = "victory-bogdy-v2.4.0-windows-x64-x86-64-v3.zip";
        let (first, second) = zip.split_at(zip.len() / 2);
        let mut release = sample(name, &zip);
        release.parts = vec![
            (format!("{name}.001"), first.len() as u64),
            (format!("{name}.002"), second.len() as u64),
        ];
        let staged = stage(data.path(), bogdy, &release, |path| {
            for ((part, _), bytes) in release.parts.iter().zip([first, second]) {
                let target = path.with_file_name(format!("{part}.part"));
                fs::write(&target, bytes).map_err(|error| error.to_string())?;
                join_part(&target, path)?;
                assert!(!target.exists());
            }
            Ok(())
        })
        .unwrap();
        let root = place(data.path(), bogdy, &release, staged).unwrap();
        assert_eq!(
            fs::read(root.join("app/victory-amd.exe")).unwrap(),
            b"MZ bogdy"
        );
        let mut adapter: crate::adapters::Adapter = storage::json(&root.join(DESCRIPTOR)).unwrap();
        adapter.normalize();
        assert!(adapter.receives_saves());
        assert_eq!(adapter.family, crate::adapters::Family::Victory);
        assert!(adapter.provenance.starts_with(&format!(
            "{PROVENANCE}https://git.victorybogdy.com/victory-bogdy/victory-bogdy/releases/tag/v1.0.0"
        )));

        // Parts joined in the wrong order do not match the published digest.
        let error = stage(data.path(), bogdy, &release, |path| {
            for bytes in [second, first] {
                let target = path.with_file_name("part");
                fs::write(&target, bytes).map_err(|error| error.to_string())?;
                join_part(&target, path)?;
            }
            Ok(())
        })
        .err()
        .unwrap();
        assert!(error.contains("the project publishes"), "{error}");
    }

    /// The Graphics page choices reach VIctory Bogdy as its own launchers up to
    /// 2.1 sent them: menu rows in VICTORY_F10_START, the output size and frame
    /// generation as switches. From V3.0 on, play.sh turns both into settings
    /// for this session. "Set in the game" sends nothing.
    #[test]
    fn bogdy_choices_become_its_start_values_and_play_sh_gets_the_install_folders() {
        let bogdy = entry("victory-bogdy").unwrap();
        let release = sample("victory-bogdy-v1.0.0-windows-x64-x86-64-v3.zip", b"zip");
        let options = descriptor(bogdy, &release)["options"].clone();
        let chosen = [
            ("RUNTIME_CONSOLE", "series-s"),
            ("RUNTIME_RESOLUTION", "3440x1440"),
            ("RUNTIME_DISPLAY_MODE", "windowed"),
            ("RUNTIME_VSYNC", "on"),
            ("RUNTIME_FRAME_RATE", "unlimited"),
            ("RUNTIME_UPSCALER", "xess"),
            ("RUNTIME_UPSCALER_MODE", "ultra-quality"),
            ("RUNTIME_SHARPENING", "0.4"),
            ("RUNTIME_FSR_VERSION", "3.1"),
            ("RUNTIME_FRAME_GENERATION", "fsr"),
            ("RUNTIME_RAY_TRACING", "lite"),
            ("RUNTIME_ANTILAG", "on"),
        ];
        // Every game option the descriptor offers is one of these variables.
        for option in options.as_array().unwrap() {
            let env = option["env"].as_str().unwrap();
            if ["RUNTIME_NETWORK", "RUNTIME_SHADERS"].contains(&env) {
                continue;
            }
            assert!(chosen.iter().any(|(name, _)| *name == env), "{env}");
        }
        let game: Vec<(&str, &str)> = chosen[1..]
            .iter()
            .map(|(name, _)| (*name, IN_GAME))
            .collect();
        let unknown: Vec<(&str, &str)> =
            chosen[1..].iter().map(|(name, _)| (*name, "x;y")).collect();
        let cases = [
            (
                chosen.to_vec(),
                "RESOLUTION=3440x1440;FRAME_GENERATOR=fsr;FRAME_GENERATION=2x",
                "display_mode=windowed;vsync=on;frame_rate=unlimited;upscaler=xess;upscaler_mode=ultra quality;upscaler_sharpening=0.4;fsr_version=3.1;ray_tracing=lite;antilag2=on",
                "2x",
                "--console series-s",
            ),
            (game, "", "unset", "unset", "--console series-x"),
            (unknown, "", "unset", "unset", "--console series-x"),
        ];
        for (env, switches, f10, generation, console) in cases {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().join("victory-bogdy");
            let log = dir.path().join("log");
            let app = root.join("app/linux");
            fs::create_dir_all(&app).unwrap();
            fs::write(
                app.join("setup.sh"),
                format!("echo \"setup $*\" >>{}\n", log.display()),
            )
            .unwrap();
            fs::write(
                app.join("play.sh"),
                format!(
                    "{{ echo \"play $*\"; echo \"$VICTORY_LAUNCHER_SWITCHES\"; echo \"${{VICTORY_F10_START-unset}}\"; echo \"${{BOGDY_FRAME_GENERATION-unset}}\"; echo \"$BOGDY_CORE_THREADS\"; echo \"$VICTORY_LINUX_DATA|$VICTORY_LINUX_PREFIX|$VICTORY_LINUX_CACHE|$VICTORY_LINUX_LOGS\"; }} >>{}\n",
                    log.display()
                ),
            )
            .unwrap();
            fs::write(root.join(WRAPPER), wrapper_script(bogdy, &release)).unwrap();
            let game_dir = dir.path().join("game");
            fs::create_dir_all(&game_dir).unwrap();
            fs::write(game_dir.join("game_scarlett_master.exe"), b"MZ").unwrap();
            let bin = dir.path().join("bin");
            fs::create_dir_all(&bin).unwrap();
            program(&bin.join("umu-run"), "#!/usr/bin/env bash\n");
            let output = std::process::Command::new("bash")
                .arg(root.join(WRAPPER))
                .arg("play")
                .arg(&game_dir)
                .env_clear()
                .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
                .env("HOME", dir.path())
                .env("VI_INSTALLATION_ROOT", &root)
                .envs(env)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            let state = root.join("state");
            let expected = format!(
                "setup --install-compiler\nplay {console} {}\n{switches}\n{f10}\n{generation}\noff\n{}|{}|{}|{}",
                game_dir.join("game_scarlett_master.exe").display(),
                state.display(),
                state.join("prefix").display(),
                state.join("cache").display(),
                state.join("logs").display(),
            );
            assert_eq!(fs::read_to_string(&log).unwrap().trim(), expected);
        }
    }

    /// VIctory Bogdy's shaders are made before its first start and after an
    /// update, with the progress lines of `victory-amd.exe prepare` 3.1.1.
    #[test]
    fn bogdy_prepares_its_shaders_once_for_each_version() {
        const MADE: &str = "echo 'containers   scanning for shaders'; echo 'PROGRESS 64/129'; printf 'PROGRESS 129/129\\r\\n'; echo 'prepare      5 / 7 made'; echo 'prepare      7 / 7 made'";
        let bogdy = entry("victory-bogdy").unwrap();
        let release = sample("victory-bogdy-v1.0.0-windows-x64-x86-64-v3.zip", b"zip");
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("victory-bogdy");
        let app = root.join("app/linux");
        fs::create_dir_all(&app).unwrap();
        fs::write(app.join("setup.sh"), "").unwrap();
        fs::write(root.join("app/victory-amd.exe"), b"MZ 1").unwrap();
        fs::write(root.join(WRAPPER), wrapper_script(bogdy, &release)).unwrap();
        let game = dir.path().join("game");
        fs::create_dir_all(&game).unwrap();
        fs::write(game.join("game_scarlett_master.exe"), b"MZ").unwrap();
        let bin = dir.path().join("bin");
        fs::create_dir_all(&bin).unwrap();
        program(&bin.join("umu-run"), "#!/usr/bin/env bash\n");
        let play_sh = |prepare: &str| {
            fs::write(
                app.join("play.sh"),
                format!(
                    "if [[ $1 == --prepare ]]; then {prepare}; exit; fi\necho \"game $*\"\nexit 3\n"
                ),
            )
            .unwrap();
        };
        // The progress and the game, as Play gets them.
        let run = |env: &[(&str, &str)]| {
            let output = std::process::Command::new("bash")
                .arg(root.join(WRAPPER))
                .arg("play")
                .arg(&game)
                .env_clear()
                .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
                .env("HOME", dir.path())
                .env("VI_INSTALLATION_ROOT", &root)
                .envs(env.iter().copied())
                .output()
                .unwrap();
            // It is the game that ends the session.
            assert_eq!(output.status.code(), Some(3));
            String::from_utf8(output.stdout)
                .unwrap()
                .lines()
                .filter_map(|line| {
                    line.strip_prefix("VI_PROGRESS ")
                        .or_else(|| line.starts_with("game ").then_some("game"))
                })
                .map(str::to_owned)
                .collect::<Vec<_>>()
        };
        let ready = "0 0 Getting ready to prepare shaders";
        let umu = "0 0 Getting what umu-launcher needs";
        let looking = "0 0 Looking for shaders in the game";
        let end = "1 1 Preparing shaders";
        let all = [
            ready,
            umu,
            looking,
            "64 129 Preparing shaders",
            "5 7 Preparing shaders from earlier sessions",
            end,
            "game",
        ];

        play_sh(MADE);
        assert_eq!(run(&[("RUNTIME_SHADERS", "game")]), ["game"]);
        assert_eq!(run(&[]), all);
        assert_eq!(run(&[]), ["game"]);
        fs::write(root.join("app/victory-amd.exe"), b"MZ 2").unwrap();
        assert_eq!(run(&[]), all);

        // Without a shader made it is tried again, with some it is not.
        fs::write(root.join("app/victory-amd.exe"), b"MZ 3").unwrap();
        play_sh("exit 30");
        for _ in 0..2 {
            assert_eq!(run(&[]), [ready, umu, end, "game"]);
        }
        play_sh("echo 'containers   scanning for shaders'; exit 5");
        assert_eq!(run(&[]), [ready, umu, looking, end, "game"]);
        assert_eq!(run(&[]), ["game"]);

        // Stopped half way: the next start goes on.
        fs::write(root.join("app/victory-amd.exe"), b"MZ 4").unwrap();
        play_sh(
            "echo 'containers   scanning for shaders'; until [[ -e $VICTORY_LINUX_CACHE/.vi-shaders.begun ]]; do sleep 0.02; done; kill -TERM 0; sleep 5",
        );
        let stopped = std::process::Command::new("setsid")
            .args(["--wait", "bash"])
            .arg(root.join(WRAPPER))
            .arg("play")
            .arg(&game)
            .env_clear()
            .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
            .env("HOME", dir.path())
            .env("VI_INSTALLATION_ROOT", &root)
            .output()
            .unwrap();
        let stopped = String::from_utf8(stopped.stdout).unwrap();
        assert!(stopped.contains(ready), "{stopped}");
        assert!(!stopped.lines().any(|line| line.starts_with("game ")));
        play_sh(MADE);
        assert_eq!(run(&[]), all);

        // A package that cannot do it starts as before.
        fs::write(app.join("play.sh"), "echo \"game $*\"; exit 3\n").unwrap();
        fs::write(root.join("app/victory-amd.exe"), b"MZ 5").unwrap();
        assert_eq!(run(&[]), ["game"]);
    }

    /// VODKA takes its game settings from `LARP_*` variables.
    /// "Set in the game" and values the runtime does not take set nothing,
    /// and the upscaler mode reaches it as the number it parses.
    #[test]
    fn game_settings_become_the_runtime_variables_and_in_game_sets_nothing() {
        const VARS: [&str; 9] = [
            "LARP_RESOLUTION",
            "LARP_DISPLAY_MODE",
            "LARP_FRAME_RATE",
            "LARP_UPSCALER",
            "LARP_UPSCALER_SCALE",
            "LARP_SHARPENING",
            "LARP_FRAME_GENERATION",
            "LARP_FRAME_GENERATOR",
            "LARP_REFLEX",
        ];
        let chosen = [
            ("RUNTIME_RESOLUTION", "2560x1440"),
            ("RUNTIME_DISPLAY_MODE", "windowed"),
            ("RUNTIME_FRAME_RATE", "40"),
            ("RUNTIME_UPSCALER", "fsr"),
            ("RUNTIME_UPSCALER_MODE", "ultra-performance"),
            ("RUNTIME_SHARPENING", "0.4"),
            ("RUNTIME_FRAME_GENERATION", "2x"),
            ("RUNTIME_FRAME_GENERATOR", "fsr"),
            ("RUNTIME_REFLEX", "off"),
        ];
        let release = sample("v1.0.0.zip", b"zip");
        for id in ["vodka"] {
            let entry = entry(id).unwrap();
            let descriptor = descriptor(entry, &release);
            let options = descriptor["options"].as_array().unwrap();
            // Every new option leaves the game in charge until it is changed.
            let game = |option: &&Value| option["id"] != "console" && option["id"] != "network";
            for option in options.iter().filter(game) {
                assert_eq!(option["default"], IN_GAME, "{id} {}", option["id"]);
                assert!(option["values"][IN_GAME].is_string());
            }
            let grouped: Vec<&str> = descriptor["optionGroups"]
                .as_array()
                .unwrap()
                .iter()
                .flat_map(|group| group["options"].as_array().unwrap())
                .map(|option| option.as_str().unwrap())
                .collect();
            for option in options {
                assert!(grouped.contains(&option["id"].as_str().unwrap()), "{id}");
            }
            // Each value offered is one the wrapper passes on.
            let script = wrapper_script(entry, &release);
            for option in options.iter().filter(|option| option["id"] != "console") {
                for value in option["values"].as_object().unwrap().keys() {
                    if value != IN_GAME {
                        assert!(script.contains(value.as_str()), "{id}: {value}");
                    }
                }
            }
            let all_game: Vec<(&str, &str)> =
                chosen.iter().map(|(name, _)| (*name, IN_GAME)).collect();
            let unknown: Vec<(&str, &str)> =
                chosen.iter().map(|(name, _)| (*name, "x;y")).collect();
            let cases = [
                (
                    chosen.to_vec(),
                    "2560x1440|windowed|40|fsr|0.334|0.4|2x|fsr|off",
                ),
                (
                    all_game,
                    "unset|unset|unset|unset|unset|unset|unset|unset|unset",
                ),
                (
                    unknown,
                    "unset|unset|unset|unset|unset|unset|unset|unset|unset",
                ),
            ];
            for (env, expected) in cases {
                let dir = tempfile::tempdir().unwrap();
                let root = dir.path().join(id);
                let log = dir.path().join("env");
                let report = format!(
                    "echo \"{}\" >{}\n",
                    VARS.map(|var| format!("${{{var}-unset}}")).join("|"),
                    log.display()
                );
                for script in ["app/linux/setup.sh", "app/linux/run.sh"] {
                    let path = root.join(script);
                    fs::create_dir_all(path.parent().unwrap()).unwrap();
                    fs::write(&path, &report).unwrap();
                }
                fs::write(root.join(WRAPPER), wrapper_script(entry, &release)).unwrap();
                fs::create_dir_all(root.join("state")).unwrap();
                fs::write(root.join("state/.compiler-installed"), b"").unwrap();
                let game = dir.path().join("game");
                fs::create_dir_all(&game).unwrap();
                fs::write(game.join("game_scarlett_master.exe"), b"MZ").unwrap();
                let bin = dir.path().join("bin");
                fs::create_dir_all(&bin).unwrap();
                program(
                    &bin.join("umu-run"),
                    &format!("#!/usr/bin/env bash\n{report}"),
                );
                let output = std::process::Command::new("bash")
                    .arg(root.join(WRAPPER))
                    .arg("play")
                    .arg(&game)
                    .env_clear()
                    .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
                    .env("HOME", dir.path())
                    .env("VI_INSTALLATION_ROOT", &root)
                    .envs(env)
                    .output()
                    .unwrap();
                assert!(
                    output.status.success(),
                    "{id}: {}",
                    String::from_utf8_lossy(&output.stderr)
                );
                assert_eq!(fs::read_to_string(&log).unwrap().trim(), expected, "{id}");
            }
        }
    }

    /// The larp-based runtimes keep versioned saves, so Saves can add saves
    /// to them.
    #[test]
    fn installed_larp_runtimes_receive_saves_and_their_launch_files_are_recognised() {
        let release = sample("v1.0.0.zip", b"zip");
        for entry in &built_in().entries {
            let mut adapter: crate::adapters::Adapter =
                serde_json::from_value(descriptor(entry, &release)).unwrap();
            adapter.normalize();
            assert!(adapter.receives_saves(), "{}", entry.id);
            let dir = tempfile::tempdir().unwrap();
            assert!(!launch_files_current(dir.path(), entry, &release));
            write_launch_files(dir.path(), entry, &release).unwrap();
            assert!(launch_files_current(dir.path(), entry, &release));
            let mut newer = release.clone();
            newer.tag = "v2.0.0".into();
            assert!(!launch_files_current(dir.path(), entry, &newer));
        }
    }

    /// LarpCity and VODKA declare their own mod loading. Modded Play keeps
    /// every piece of state in the launcher-named folders and loads the
    /// prepared mods; vanilla Play turns the runtime's loader off.
    #[test]
    fn modded_play_uses_the_launcher_folders_and_vanilla_loads_no_mods() {
        use std::os::unix::fs::PermissionsExt;
        let release = sample("v1.0.0.zip", b"zip");
        for id in ["larpcity", "vodka"] {
            let entry = entry(id).unwrap();
            let declared = descriptor(entry, &release)["mods"].clone();
            assert_eq!(declared["formats"], json!(["dll", "asi"]), "{id}");
            for modded in [true, false] {
                let dir = tempfile::tempdir().unwrap();
                let root = dir.path().join(id);
                let log = dir.path().join("env");
                let report = format!(
                    "echo \"${{WINEPREFIX-unset}}|${{LARP_LINUX_DATA-unset}}|${{LARP_DATA_DIR-unset}}|${{LARP_MODS_DIR-unset}}|${{LARP_NO_MODS-unset}}\" >>{}\n",
                    log.display()
                );
                for script in ["app/linux/setup.sh", "app/linux/run.sh"] {
                    let path = root.join(script);
                    fs::create_dir_all(path.parent().unwrap()).unwrap();
                    fs::write(&path, &report).unwrap();
                }
                fs::write(root.join(WRAPPER), wrapper_script(entry, &release)).unwrap();
                let game = dir.path().join("game");
                fs::create_dir_all(&game).unwrap();
                fs::write(game.join("game_scarlett_master.exe"), b"MZ").unwrap();
                let bin = dir.path().join("bin");
                fs::create_dir_all(&bin).unwrap();
                program(&bin.join("umu-run"), "#!/usr/bin/env bash\n");
                // The prepared mods, and their folder that stays.
                let (deploy, mods) = (dir.path().join("deploy"), dir.path().join("mods"));
                fs::create_dir_all(&deploy).unwrap();
                fs::create_dir_all(mods.join("overlay")).unwrap();
                fs::write(mods.join("overlay.asi"), b"MZ").unwrap();
                fs::write(mods.join("overlay/hud.ini"), b"x=1").unwrap();
                let state = dir.path().join("mod-state");
                let folders = ["00-saves", "01-wine-prefix", "02-config"];
                for folder in folders {
                    fs::create_dir_all(state.join(folder)).unwrap();
                }
                // What earlier versions left: a copy that cannot be written.
                let loaded = state
                    .join("01-wine-prefix/pfx/drive_c/users/steamuser/AppData/Local/larp/mods");
                if modded {
                    fs::create_dir_all(loaded.join("overlay")).unwrap();
                    fs::write(loaded.join("overlay/hud.ini"), b"old").unwrap();
                    let read_only = fs::Permissions::from_mode(0o500);
                    fs::set_permissions(loaded.join("overlay"), read_only).unwrap();
                }
                let mut command = std::process::Command::new("bash");
                command
                    .arg(root.join(WRAPPER))
                    .arg("play")
                    .arg(&game)
                    .env_clear()
                    .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
                    .env("HOME", dir.path())
                    .env("VI_INSTALLATION_ROOT", &root);
                if modded {
                    command
                        .env("VI_SESSION", "modded")
                        .env("VI_MOD_DEPLOYMENT", &deploy)
                        .env("VI_MOD_FOLDER", &mods)
                        .env("VI_MOD_STATE_COUNT", "3");
                    for (index, (kind, folder)) in ["saves", "wine-prefix", "config"]
                        .into_iter()
                        .zip(folders)
                        .enumerate()
                    {
                        command
                            .env(format!("VI_MOD_STATE_{index}_KIND"), kind)
                            .env(format!("VI_MOD_STATE_{index}_SOURCE"), state.join(folder));
                    }
                }
                for start in 1..=2 {
                    let output = command.output().unwrap();
                    assert!(
                        output.status.success(),
                        "{id}, start {start}: {}",
                        String::from_utf8_lossy(&output.stderr)
                    );
                }
                // setup.sh once, then run.sh twice: all see the same state.
                let lines = fs::read_to_string(&log).unwrap();
                let lines: Vec<&str> = lines.lines().collect();
                assert_eq!(lines.len(), 3, "{id}: {lines:?}");
                assert!(lines.iter().all(|line| *line == lines[0]), "{id}");
                let fields: Vec<&str> = lines[1].split('|').collect();
                let (saves, prefix, config) = (
                    state.join("00-saves"),
                    state.join("01-wine-prefix"),
                    state.join("02-config"),
                );
                let windows = |path: &Path| format!("Z:{}", path.display()).replace('/', "\\");
                match (id, modded) {
                    ("larpcity", true) => {
                        assert_eq!(
                            fields,
                            [
                                prefix.to_str().unwrap(),
                                config.to_str().unwrap(),
                                &windows(&saves),
                                "unset",
                                "unset"
                            ]
                        );
                        assert_eq!(fs::read(loaded.join("overlay.asi")).unwrap(), b"MZ");
                        fs::write(loaded.join("overlay/hud.ini"), b"x=2").unwrap();
                        let kept = fs::read(mods.join("overlay/hud.ini")).unwrap();
                        assert_eq!(kept, b"x=2", "settings land in the folder that stays");
                        assert!(config.join(".setup-done").is_file());
                        assert!(!root.join("state/.setup-done").exists());
                    }
                    ("vodka", true) => {
                        assert_eq!(
                            fields,
                            [
                                prefix.to_str().unwrap(),
                                saves.to_str().unwrap(),
                                "unset",
                                mods.to_str().unwrap(),
                                "unset"
                            ]
                        );
                        assert!(config.join(".compiler-installed").is_file());
                    }
                    ("larpcity", false) => {
                        assert_eq!(
                            fields,
                            [
                                "unset",
                                root.join("state").to_str().unwrap(),
                                "unset",
                                "unset",
                                "1"
                            ]
                        );
                    }
                    _ => {
                        assert_eq!(
                            fields,
                            [
                                root.join("state/prefix").to_str().unwrap(),
                                root.join("state/data").to_str().unwrap(),
                                "unset",
                                "unset",
                                "1"
                            ]
                        );
                    }
                }
                if !modded {
                    assert!(fs::read_dir(&prefix).unwrap().next().is_none(), "{id}");
                }
            }
        }
    }

    /// A modded session without its folders stops before the runtime runs.
    #[test]
    fn a_modded_session_without_its_folders_does_not_start() {
        let release = sample("v1.0.0.zip", b"zip");
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("larpcity");
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join(WRAPPER),
            wrapper_script(entry("larpcity").unwrap(), &release),
        )
        .unwrap();
        let output = std::process::Command::new("bash")
            .arg(root.join(WRAPPER))
            .arg("play")
            .arg(dir.path())
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("VI_INSTALLATION_ROOT", &root)
            .env("VI_SESSION", "modded")
            .env("VI_MOD_DEPLOYMENT", dir.path())
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(
            String::from_utf8_lossy(&output.stderr)
                .contains("did not name the modded saves folder")
        );
    }

    /// The wrappers never pick a Proton themselves: LarpCity and VODKA skip
    /// builds known to crash the game, and umu-run otherwise uses UMU-Proton.
    /// Only `state/proton-path` names one.
    #[test]
    fn proton_path_comes_before_the_launchers_choice_and_that_before_the_scripts() {
        let tool = |path: &Path, body: &str| {
            program(path, &format!("#!/usr/bin/env bash\n{body}\n"));
        };
        for id in ["larpcity", "vodka"] {
            let entry = entry(id).unwrap();
            let asset = entry.asset.sample();
            let release = sample(&asset, b"x");
            for (file, named, expected) in [
                (false, None, "unset"),
                (false, Some("/opt/chosen proton"), "/opt/chosen proton"),
                (true, Some("/opt/chosen proton"), "/opt/my-proton"),
            ] {
                let dir = tempfile::tempdir().unwrap();
                let root = dir.path().join(id);
                let log = dir.path().join("proton");
                let record = format!("echo \"${{PROTONPATH-unset}}\" >{}", log.display());
                for script in ["app/linux/setup.sh", "app/linux/run.sh"] {
                    tool(&root.join(script), &record);
                }
                fs::create_dir_all(root.join("state/pfx")).unwrap();
                fs::create_dir_all(root.join("app/D3D12")).unwrap();
                fs::write(root.join("app/D3D12/D3D12Core.dll"), b"").unwrap();
                fs::write(root.join(WRAPPER), wrapper_script(entry, &release)).unwrap();
                let game = dir.path().join("game");
                fs::create_dir_all(&game).unwrap();
                fs::write(game.join("game_scarlett_master.exe"), b"MZ").unwrap();
                let home = dir.path().join("home");
                tool(
                    &home.join(".local/share/Steam/compatibilitytools.d/proton-z/proton"),
                    "true",
                );
                let bin = dir.path().join("bin");
                tool(&bin.join("umu-run"), &record);
                if file {
                    fs::write(root.join("state/proton-path"), "/opt/my-proton\n").unwrap();
                }
                let output = std::process::Command::new("bash")
                    .arg(root.join(WRAPPER))
                    .arg("play")
                    .arg(&game)
                    .env_clear()
                    .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
                    .env("HOME", &home)
                    .env("VI_INSTALLATION_ROOT", &root)
                    .envs(named.map(|path| (crate::needs::PROTON_ENV, path)))
                    .output()
                    .unwrap();
                assert!(
                    output.status.success(),
                    "{id}: {}",
                    String::from_utf8_lossy(&output.stderr)
                );
                assert_eq!(fs::read_to_string(&log).unwrap().trim(), expected, "{id}");
            }
        }
    }

    /// LarpCity's setup.sh runs `WINEPREFIX=<prefix>/pfx winetricks -q
    /// d3dcompiler_47`. The wrapper routes that through umu, so Proton's Wine
    /// runs it, and falls back to the system winetricks only for a Proton
    /// without its own.
    #[test]
    fn larpcity_setup_runs_winetricks_with_protons_wine() {
        use std::os::unix::fs::symlink;
        let tool = |path: &Path, body: &str| {
            program(path, &format!("#!/usr/bin/env bash\n{body}\n"));
        };
        let larpcity = entry("larpcity").unwrap();
        let release = sample("larp-v1.0.0-linux-linux-FULL.zip", b"zip");
        for own_winetricks in [true, false] {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().join("larpcity");
            let prefix = root.join("state/pfx");
            fs::create_dir_all(&prefix).unwrap();
            symlink(".", prefix.join("pfx")).unwrap();
            fs::create_dir_all(root.join("app/linux")).unwrap();
            tool(
                &root.join("app/linux/setup.sh"),
                "WINEPREFIX=\"$LARP_LINUX_DATA/pfx/pfx\" winetricks -q d3dcompiler_47",
            );
            tool(&root.join("app/linux/run.sh"), "true");
            fs::write(root.join(WRAPPER), wrapper_script(larpcity, &release)).unwrap();
            let game = dir.path().join("game");
            fs::create_dir_all(&game).unwrap();
            fs::write(game.join("game_scarlett_master.exe"), b"MZ").unwrap();
            let proton = dir.path().join("proton");
            fs::create_dir_all(proton.join("protonfixes")).unwrap();
            if own_winetricks {
                tool(&proton.join("protonfixes/winetricks"), "true");
            }
            let bin = dir.path().join("bin");
            fs::create_dir_all(&bin).unwrap();
            let log = dir.path().join("calls");
            let record = format!(
                "echo \"$(basename \"$0\") $* in $WINEPREFIX${{WINEDLLOVERRIDES:+ with $WINEDLLOVERRIDES}}\" >>{}",
                log.display()
            );
            tool(&bin.join("umu-run"), &record);
            tool(&bin.join("winetricks"), &record);
            fs::write(root.join("state/proton-path"), proton.display().to_string()).unwrap();

            let output = std::process::Command::new("bash")
                .arg(root.join(WRAPPER))
                .arg("play")
                .arg(&game)
                .env_clear()
                .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
                .env("HOME", dir.path())
                .env("VI_INSTALLATION_ROOT", &root)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            let calls = fs::read_to_string(&log).unwrap();
            let expected = if own_winetricks {
                format!(
                    "umu-run winetricks d3dcompiler_47 in {}\n",
                    prefix.display()
                )
            } else {
                format!(
                    "winetricks -q d3dcompiler_47 in {}/pfx with mscoree,mshtml=\n",
                    prefix.display()
                )
            };
            assert_eq!(calls, expected);
            assert!(root.join("state/.setup-done").exists());
        }
    }

    #[test]
    fn a_built_release_names_its_source_and_commit_and_is_ours() {
        let mut release = sample("larp-v1.3.1-linux-linux-FULL.zip", b"x");
        release.tag = "v1.3.1".into();
        release.built = Some(Built {
            git_ref: "release/linux-v1.3.1".into(),
            commit: "616b4395f154fcd0c8fc456225a0d1020d921add".into(),
        });
        let larpcity = entry("larpcity").unwrap();
        let provenance = descriptor(larpcity, &release)["provenance"]
            .as_str()
            .unwrap()
            .to_owned();
        assert_eq!(
            provenance,
            "Built by VI Launcher from https://git.larpcity.xyz/larpcity/larp at v1.3.1 (release/linux-v1.3.1 @ 616b4395f154)"
        );
        assert!(ours(&provenance));
        let mut adapter: crate::adapters::Adapter =
            serde_json::from_value(descriptor(larpcity, &release)).unwrap();
        adapter.normalize();
        assert!(adapter.receives_saves(), "a built runtime receives saves");
        assert!(ours("Installed by VI Launcher from x"));
        assert!(!ours("My own build"));
        let installed = Installed {
            tag: "v1.3.1".into(),
            built: release.built.clone(),
            ..Default::default()
        };
        assert!(current(Some(&installed), &release));
        let mut moved = release.clone();
        moved.built.as_mut().unwrap().commit = "0".repeat(40);
        assert!(!current(Some(&installed), &moved));
        let download = Installed {
            tag: "v1.3.1".into(),
            ..Default::default()
        };
        assert!(
            !current(Some(&download), &release),
            "a download is not the build"
        );
    }

    #[test]
    fn only_larpcity_can_be_built_and_pins_are_well_formed() {
        let data = tempfile::tempdir().unwrap();
        let buildable: Vec<_> = shown(data.path())
            .into_iter()
            .filter(|item| item.build_cost.is_some())
            .map(|item| item.id)
            .collect();
        assert_eq!(buildable, ["larpcity"]);
        for pin in crate::runtime_build::LARPCITY.pins {
            let file = pin.path.rsplit('/').next().unwrap();
            assert!(pin.url.starts_with("https://raw.githubusercontent.com/"));
            assert!(pin.url.ends_with(file), "{}", pin.url);
            assert_eq!(pin.sha256.len(), 64);
        }
        assert_eq!(crate::runtime_build::LARPCITY.pins.len(), 6);
        assert!(crate::runtime_build::VODKA.pins.is_empty());
    }

    #[test]
    fn only_plain_https_links_reach_the_browser() {
        assert!(is_web_link("https://github.com/larpcity/larp"));
        assert!(is_web_link(
            "https://github.com/larpcity/larp/releases/tag/v1.3.1"
        ));
        for bad in [
            "http://github.com/x",
            "file:///etc/passwd",
            "https://",
            "https://user@evil.example/",
            "https://github.com/a b",
            "https://github.com/\"x",
            "javascript:alert(1)",
            "--help",
        ] {
            assert!(!is_web_link(bad), "{bad}");
        }
    }

    #[test]
    fn one_install_runs_at_a_time() {
        let slot = Slot::claim("vodka").unwrap();
        assert!(Slot::claim("larpcity").unwrap_err().contains("vodka"));
        assert_eq!(progress().unwrap().id, "vodka");
        drop(slot);
        assert!(progress().is_none());
        drop(Slot::claim("larpcity").unwrap());
        // Cancel reaches the install that holds the slot, and only that one.
        let slot = Slot::claim("vodka").unwrap();
        let token = install_token();
        cancel_install();
        assert!(token.is_cancelled());
        drop(slot);
        cancel_install();
        let slot = Slot::claim("vodka").unwrap();
        assert!(
            !install_token().is_cancelled(),
            "a new install starts fresh"
        );
        drop(slot);
    }
}

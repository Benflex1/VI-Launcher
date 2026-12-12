//! Launcher-managed runtime installations (C02a).
//!
//! Layout under the launcher data directory:
//!
//! ```text
//! runtimes/<runtime-id>/<release>/          one generation of upstream files
//! managed-records/<runtime-id>/<release>.json   launcher-owned install record
//! runtime-state/<installation-id>/          persistent config and saves
//! staging/  transactions/                   shared foundation working areas
//! ```
//!
//! Rules:
//!
//! - Nothing the launcher owns is written into the runtime files except the
//!   Ready marker that native preparation produces in staging. Install
//!   records live outside the tree, so an archive can never supply or forge
//!   one.
//! - An install needs a verified archive digest: an exact upstream checksum
//!   or a reviewed archive pin. The archive digest and the executable digest
//!   are recorded separately.
//! - Install, repair and removal are filesystem transactions
//!   ([`crate::transaction`]). A failure or crash at any point leaves either
//!   the previous state or the complete new state.
//! - A repair builds a verified replacement generation from the exact
//!   recorded archive and swaps it in; protected files are never edited in
//!   place. Persistent state lives outside generations and is not touched.
//! - Removal never deletes persistent state. It stays under
//!   `runtime-state/` and is reattached if the same release is reinstalled.
//! - Nothing here is reachable while [`crate::contract::LifecyclePolicy`]
//!   keeps managed installation disabled, except listing and removal.

use crate::archive::{self, Format, Policy, Report};
use crate::cancel::CancelToken;
use crate::contract::InstallationId;
use crate::lifecycle::{Provenance, verify_digest};
use crate::native::{InstallContract, READY_MARKER};
use crate::registry::Origin;
use crate::staging::{StagingArea, ensure_free_space};
use crate::storage;
use crate::transaction::TransactionStore;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Current install-record schema.
pub const RECORD_VERSION: u32 = 1;

const RUNTIMES: &str = "runtimes";
const RECORDS: &str = "managed-records";
const STATE: &str = "runtime-state";
const STAGING: &str = "staging";
const TRANSACTIONS: &str = "transactions";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileDigest {
    pub path: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveDigest {
    pub name: String,
    pub sha256: String,
}

/// What the launcher knows about one managed installation. Written by the
/// launcher only, outside the runtime tree.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagedRecord {
    pub version: u32,
    pub runtime_id: String,
    pub release: String,
    /// Increases with every verified replacement (repair).
    pub generation: u32,
    pub provenance: Provenance,
    pub archive: ArchiveDigest,
    pub executable: FileDigest,
    /// Every file the archive contributed, relative to the installation root.
    pub files: Vec<FileDigest>,
    pub installed: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repaired: Option<u64>,
}

/// One install or repair request. Every digest here comes from the backend:
/// an upstream checksum fetched by the launcher or a reviewed pin.
pub struct InstallRequest<'a> {
    pub runtime_id: &'a str,
    pub release: &'a str,
    pub archive: &'a Path,
    /// Exact upstream asset file name; selects the archive format.
    pub archive_name: &'a str,
    /// Parsed with [`crate::lifecycle::parse_checksums`].
    pub upstream_sha256: Option<&'a str>,
    /// Reviewed archive pin from a bundled install contract.
    pub reviewed_sha256: Option<&'a str>,
    /// Executable path, relative to the installation root.
    pub executable: &'a str,
    /// Reviewed executable pin, checked after extraction.
    pub executable_sha256: Option<&'a str>,
    pub contract: Option<&'a InstallContract>,
    pub cancel: &'a CancelToken,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledVersion {
    pub id: String,
    pub version: String,
    pub path: PathBuf,
    /// Kept for the existing frontend shape; managed installs use the bundled
    /// descriptor with the runtime ID.
    pub adapter_id: String,
    pub installation_id: InstallationId,
    /// `None` for a directory without a launcher record (an alpha install or
    /// an orphan). Such a version can be removed but not activated.
    pub generation: Option<u32>,
}

/// Result of checking an installation against its record.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Verification {
    pub missing: Vec<String>,
    pub changed: Vec<String>,
}

impl Verification {
    pub fn healthy(&self) -> bool {
        self.missing.is_empty() && self.changed.is_empty()
    }
}

/// Verified, prepared content waiting in a staging directory.
struct Staged {
    stage: crate::staging::StagingDir,
    content: PathBuf,
    record: ManagedRecord,
}

pub struct ManagedStore {
    data: PathBuf,
}

impl ManagedStore {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            data: data_dir.to_path_buf(),
        }
    }

    fn runtime_dir(&self, runtime_id: &str) -> Result<PathBuf, String> {
        if !storage::id(runtime_id) {
            return Err("Invalid runtime id".into());
        }
        Ok(self.data.join(RUNTIMES).join(runtime_id))
    }

    pub fn version_dir(&self, runtime_id: &str, release: &str) -> Result<PathBuf, String> {
        Ok(self.runtime_dir(runtime_id)?.join(safe_version(release)?))
    }

    fn record_path(&self, runtime_id: &str, release: &str) -> Result<PathBuf, String> {
        if !storage::id(runtime_id) {
            return Err("Invalid runtime id".into());
        }
        Ok(self
            .data
            .join(RECORDS)
            .join(runtime_id)
            .join(format!("{}.json", safe_version(release)?)))
    }

    /// The installation ID of a managed release. Derived from the managed
    /// path, which repairs keep, so state stays attached across generations.
    pub fn installation_id(
        &self,
        runtime_id: &str,
        release: &str,
    ) -> Result<InstallationId, String> {
        Ok(InstallationId::derive(
            runtime_id,
            Origin::Managed,
            &self.version_dir(runtime_id, release)?,
        ))
    }

    /// Persistent configuration and saves of one installation.
    pub fn state_root(&self, installation: &InstallationId) -> PathBuf {
        self.data.join(STATE).join(installation.as_str())
    }

    pub fn record(&self, runtime_id: &str, release: &str) -> Result<Option<ManagedRecord>, String> {
        let path = self.record_path(runtime_id, release)?;
        match storage::json::<ManagedRecord>(&path) {
            Ok(record) => {
                if record.version > RECORD_VERSION {
                    return Err(format!(
                        "{} uses install-record schema {}; this launcher supports up to {RECORD_VERSION}. Update VI Launcher.",
                        path.display(),
                        record.version
                    ));
                }
                if record.runtime_id != runtime_id || record.release != safe_version(release)? {
                    return Err(format!(
                        "{} does not describe {runtime_id} {release}",
                        path.display()
                    ));
                }
                Ok(Some(record))
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(format!("Cannot read {}: {error}", path.display())),
        }
    }

    /// Verifies the archive, extracts it into a fresh staging directory,
    /// checks the executable and prepares native state. Nothing outside the
    /// staging directory changes except creating the persistent state root.
    fn stage(&self, request: &InstallRequest, generation: u32) -> Result<Staged, String> {
        let release = safe_version(request.release)?;
        let version_dir = self.version_dir(request.runtime_id, &release)?;
        let format = Format::from_name(request.archive_name)
            .ok_or("Unsupported archive format (expected .zip or .tar.gz)")?;

        // A checksum published next to the archive proves only that the
        // download matches that checksum, not who published it. Installing
        // needs an independently reviewed archive pin and executable pin.
        let Some(reviewed) = request.reviewed_sha256 else {
            return Err(
                "This release archive has no reviewed digest. A checksum published next to it is not independent evidence of who published it, so nothing was installed."
                    .into(),
            );
        };
        if request.executable_sha256.is_none() {
            return Err(
                "This runtime has no reviewed executable digest, so nothing was installed.".into(),
            );
        }
        let actual = crate::adapters::hash_file(request.archive).map_err(|e| e.to_string())?;
        if let Some(expected) = request.upstream_sha256
            && !verify_digest(&actual, expected)
        {
            return Err(
                "The archive does not match its upstream checksum; nothing was installed.".into(),
            );
        }
        if !verify_digest(&actual, reviewed) {
            return Err(
                "The archive does not match its reviewed digest; nothing was installed.".into(),
            );
        }
        let provenance = Provenance::classify(&actual, request.upstream_sha256, Some(reviewed));

        let size = fs::metadata(request.archive)
            .map_err(|e| e.to_string())?
            .len();
        storage::private_dir(&self.data).map_err(|e| e.to_string())?;
        // Room for the extracted tree next to the archive.
        ensure_free_space(&self.data, size.saturating_mul(3))?;
        let area = StagingArea::new(&self.data.join(STAGING)).map_err(|e| e.to_string())?;
        let stage = area.create("install").map_err(|e| e.to_string())?;
        let tree = stage.path().join("tree");
        fs::create_dir(&tree).map_err(|e| e.to_string())?;
        let report = archive::extract(
            request.archive,
            format,
            &tree,
            Policy::RUNTIME,
            request.cancel,
        )?;
        request.cancel.check()?;

        let strip = request
            .contract
            .and_then(|contract| contract.strip_top_level.as_deref());
        let prefix = content_prefix(&tree, &report, strip)?;
        let content = match &prefix {
            Some(prefix) => archive::resolve_below(&tree, prefix)?,
            None => tree.clone(),
        };
        let files = manifest(&report, prefix.as_deref());
        if files.iter().any(|file| file.path == READY_MARKER) {
            return Err(
                "The archive contains a launcher Ready marker; refusing to install it.".into(),
            );
        }

        let executable = files
            .iter()
            .find(|file| file.path == request.executable)
            .cloned()
            .ok_or_else(|| format!("The archive does not contain {}", request.executable))?;
        if !request
            .executable_sha256
            .is_some_and(|expected| verify_digest(&executable.sha256, expected))
        {
            return Err("The extracted executable does not match its reviewed digest; nothing was installed.".into());
        }

        if let Some(contract) = request.contract {
            let installation =
                InstallationId::derive(request.runtime_id, Origin::Managed, &version_dir);
            let state = self.state_root(&installation);
            storage::private_dir(&self.data.join(STATE)).map_err(|e| e.to_string())?;
            storage::private_dir(&state).map_err(|e| e.to_string())?;
            crate::native::prepare_staged(&content, &version_dir, &state, contract)?;
        }
        request.cancel.check()?;

        let record = ManagedRecord {
            version: RECORD_VERSION,
            runtime_id: request.runtime_id.to_owned(),
            release,
            generation,
            provenance,
            archive: ArchiveDigest {
                name: request.archive_name.to_owned(),
                sha256: actual,
            },
            executable,
            files,
            installed: storage::now(),
            repaired: None,
        };
        storage::write_json(&stage.path().join("record.json"), &record)
            .map_err(|e| e.to_string())?;
        Ok(Staged {
            stage,
            content,
            record,
        })
    }

    fn transactions(&self) -> Result<TransactionStore, String> {
        TransactionStore::new(&self.data.join(TRANSACTIONS)).map_err(|e| e.to_string())
    }

    fn prepare_parents(&self, runtime_id: &str) -> Result<(), String> {
        let runtimes = self.data.join(RUNTIMES);
        let records = self.data.join(RECORDS);
        for dir in [
            &runtimes,
            &runtimes.join(runtime_id),
            &records,
            &records.join(runtime_id),
        ] {
            storage::private_dir(dir).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Installs a verified archive as a new managed release. Refuses a
    /// release that is already installed.
    pub fn install(&self, request: &InstallRequest) -> Result<InstalledVersion, String> {
        let version_dir = self.version_dir(request.runtime_id, request.release)?;
        let record_path = self.record_path(request.runtime_id, request.release)?;
        if fs::symlink_metadata(&version_dir).is_ok() || fs::symlink_metadata(&record_path).is_ok()
        {
            return Err(format!("Version {} is already installed", request.release));
        }
        let staged = self.stage(request, 1)?;
        self.prepare_parents(request.runtime_id)?;
        let installation = self.installation_id(request.runtime_id, request.release)?;
        let mut transaction = self
            .transactions()?
            .begin("install", Some(&installation))
            .map_err(|e| e.to_string())?;
        let placed = transaction
            .place(&staged.content, &version_dir)
            .and_then(|()| {
                transaction.place(&staged.stage.path().join("record.json"), &record_path)
            });
        if let Err(error) = placed {
            let _ = transaction.rollback();
            return Err(if error.kind() == io::ErrorKind::AlreadyExists {
                format!("Version {} is already installed", request.release)
            } else {
                format!("Installation failed and was rolled back: {error}")
            });
        }
        transaction
            .commit()
            .map_err(|e| format!("Installation could not be committed: {e}"))?;
        drop(staged.stage);
        Ok(self.view(
            request.runtime_id,
            &staged.record.release,
            Some(staged.record.generation),
        ))
    }

    /// Replaces a managed release with a verified new generation built from
    /// the exact archive recorded at install time. The new generation must
    /// reproduce every recorded file. Persistent state is not touched.
    pub fn repair(&self, request: &InstallRequest) -> Result<InstalledVersion, String> {
        let record = self
            .record(request.runtime_id, request.release)?
            .ok_or("This version has no launcher install record, so it cannot be repaired. Remove it and install it again.")?;
        let actual = crate::adapters::hash_file(request.archive).map_err(|e| e.to_string())?;
        if !verify_digest(&actual, &record.archive.sha256)
            || request.archive_name != record.archive.name
        {
            return Err("Repair needs the same archive the installation was made from; nothing was changed.".into());
        }
        let version_dir = self.version_dir(request.runtime_id, request.release)?;
        if !fs::symlink_metadata(&version_dir).is_ok_and(|meta| meta.is_dir()) {
            return Err("That managed version does not exist".into());
        }
        let mut staged = self.stage(request, record.generation.saturating_add(1))?;
        if staged.record.files != record.files || staged.record.executable != record.executable {
            return Err(
                "The archive no longer reproduces the recorded installation; nothing was changed."
                    .into(),
            );
        }
        staged.record.installed = record.installed;
        staged.record.repaired = Some(storage::now());
        let record_file = staged.stage.path().join("record.json");
        storage::write_json(&record_file, &staged.record).map_err(|e| e.to_string())?;

        let installation = self.installation_id(request.runtime_id, request.release)?;
        let record_path = self.record_path(request.runtime_id, request.release)?;
        let mut transaction = self
            .transactions()?
            .begin("repair", Some(&installation))
            .map_err(|e| e.to_string())?;
        let replaced = transaction
            .replace(&staged.content, &version_dir)
            .and_then(|()| transaction.replace(&record_file, &record_path));
        if let Err(error) = replaced {
            let _ = transaction.rollback();
            return Err(format!("Repair failed and was rolled back: {error}"));
        }
        transaction
            .commit()
            .map_err(|e| format!("Repair could not be committed: {e}"))?;
        drop(staged.stage);
        Ok(self.view(
            request.runtime_id,
            &staged.record.release,
            Some(staged.record.generation),
        ))
    }

    /// Compares an installation with its record without following links.
    pub fn verify(&self, runtime_id: &str, release: &str) -> Result<Verification, String> {
        let record = self
            .record(runtime_id, release)?
            .ok_or("This version has no launcher install record")?;
        let root = self.version_dir(runtime_id, release)?;
        let mut result = Verification::default();
        for file in &record.files {
            let path = match archive::resolve_below(&root, &file.path) {
                Ok(path) => path,
                Err(_) => {
                    result.changed.push(file.path.clone());
                    continue;
                }
            };
            match fs::symlink_metadata(&path) {
                Ok(meta) if meta.is_file() => {
                    let actual = crate::adapters::hash_file(&path).map_err(|e| e.to_string())?;
                    if meta.len() != file.size || !verify_digest(&actual, &file.sha256) {
                        result.changed.push(file.path.clone());
                    }
                }
                Ok(_) => result.changed.push(file.path.clone()),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    result.missing.push(file.path.clone());
                }
                Err(error) => return Err(error.to_string()),
            }
        }
        Ok(result)
    }

    fn view(&self, runtime_id: &str, release: &str, generation: Option<u32>) -> InstalledVersion {
        let path = self.data.join(RUNTIMES).join(runtime_id).join(release);
        InstalledVersion {
            id: runtime_id.to_owned(),
            version: release.to_owned(),
            installation_id: InstallationId::derive(runtime_id, Origin::Managed, &path),
            path,
            adapter_id: runtime_id.to_owned(),
            generation,
        }
    }

    /// Every managed release directory of a runtime, recorded or not.
    pub fn list_versions(&self, runtime_id: &str) -> Vec<InstalledVersion> {
        let Ok(dir) = self.runtime_dir(runtime_id) else {
            return vec![];
        };
        let Ok(entries) = fs::read_dir(&dir) else {
            return vec![];
        };
        let mut versions: Vec<InstalledVersion> = entries
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
            .filter_map(|entry| {
                let release = entry.file_name().to_str()?.to_owned();
                safe_version(&release).ok()?;
                let generation = self
                    .record(runtime_id, &release)
                    .ok()
                    .flatten()
                    .map(|record| record.generation);
                Some(self.view(runtime_id, &release, generation))
            })
            .collect();
        versions.sort_by(|a, b| a.version.cmp(&b.version));
        versions
    }

    /// Removes a managed release and its record in one transaction. Refuses
    /// the active release. Persistent state under `runtime-state/` is kept.
    /// Checks that a version exists and is not active, and returns its
    /// folder. Nothing is changed.
    pub fn removable(
        &self,
        runtime_id: &str,
        release: &str,
        active: bool,
    ) -> Result<PathBuf, String> {
        if active {
            return Err("Switch to another version before removing the active one".into());
        }
        let dir = self.version_dir(runtime_id, release)?;
        if !fs::symlink_metadata(&dir).is_ok_and(|meta| meta.is_dir()) {
            return Err("That managed version does not exist".into());
        }
        Ok(dir)
    }

    pub fn remove_version(
        &self,
        runtime_id: &str,
        release: &str,
        active: bool,
    ) -> Result<u64, String> {
        let dir = self.removable(runtime_id, release, active)?;
        let bytes = dir_size(&dir);
        let record = self.record_path(runtime_id, release)?;
        let installation = self.installation_id(runtime_id, release)?;
        let mut transaction = self
            .transactions()?
            .begin("remove", Some(&installation))
            .map_err(|e| e.to_string())?;
        let removed = transaction.remove(&dir).and_then(|()| {
            if fs::symlink_metadata(&record).is_ok() {
                transaction.remove(&record)
            } else {
                Ok(())
            }
        });
        if let Err(error) = removed {
            let _ = transaction.rollback();
            return Err(format!("Removal failed and was rolled back: {error}"));
        }
        transaction
            .commit()
            .map_err(|e| format!("Removal could not be committed: {e}"))?;
        Ok(bytes)
    }

    pub fn disk_usage(&self) -> u64 {
        dir_size(&self.data.join(RUNTIMES))
    }

    /// Finishes or rolls back interrupted installs, repairs and removals, and
    /// removes abandoned staging directories. Run once at startup, before
    /// discovery, under the engine's exclusive lock.
    /// Transactions in the shared store that recovery could not resolve.
    /// An error means the store cannot be inspected and must be treated as
    /// blocked.
    pub fn unresolved(&self) -> Result<Vec<crate::transaction::Unresolved>, String> {
        if fs::symlink_metadata(self.data.join(TRANSACTIONS)).is_err() {
            return Ok(Vec::new());
        }
        self.transactions()?.unresolved()
    }

    /// Refuses a managed-store operation while any transaction in the shared
    /// store is unresolved; its files may overlap this operation's.
    pub fn ready(&self) -> Result<(), String> {
        match self.unresolved()?.first() {
            Some(blocked) => Err(blocked.message()),
            None => Ok(()),
        }
    }

    pub fn recover(&self) -> Vec<String> {
        let mut notes = vec![];
        if let Ok(area) = StagingArea::new(&self.data.join(STAGING)) {
            let swept = area.sweep();
            if swept > 0 {
                notes.push(format!("Removed {swept} abandoned staging directories"));
            }
        }
        if fs::symlink_metadata(self.data.join(TRANSACTIONS)).is_ok()
            && let Ok(store) = self.transactions()
        {
            for outcome in store.recover() {
                notes.push(format!("{outcome:?}"));
            }
        }
        notes
    }
}

/// Decides the archive's content root: a declared wrapper directory, or the
/// single top-level directory when the archive has nothing else.
fn content_prefix(
    tree: &Path,
    report: &Report,
    strip: Option<&str>,
) -> Result<Option<String>, String> {
    if let Some(wrapper) = strip {
        let wrapper = wrapper.trim_end_matches('/');
        let resolved = archive::resolve_below(tree, wrapper)?;
        return Ok(fs::symlink_metadata(&resolved)
            .is_ok_and(|meta| meta.is_dir())
            .then(|| wrapper.to_owned()));
    }
    let mut tops = report
        .files
        .iter()
        .map(|file| file.path.as_str())
        .chain(report.directories.iter().map(String::as_str))
        .map(|path| path.split('/').next().unwrap_or(path))
        .collect::<Vec<_>>();
    tops.sort_unstable();
    tops.dedup();
    match tops.as_slice() {
        [only]
            if report
                .files
                .iter()
                .all(|file| file.path.starts_with(&format!("{only}/"))) =>
        {
            Ok(Some((*only).to_owned()))
        }
        _ => Ok(None),
    }
}

fn manifest(report: &Report, prefix: Option<&str>) -> Vec<FileDigest> {
    let mut files: Vec<FileDigest> = report
        .files
        .iter()
        .filter_map(|file| {
            let path = match prefix {
                Some(prefix) => file.path.strip_prefix(prefix)?.strip_prefix('/')?,
                None => file.path.as_str(),
            };
            Some(FileDigest {
                path: path.to_owned(),
                size: file.size,
                sha256: file.sha256.clone(),
            })
        })
        .collect();
    files.sort_by(|a, b| a.path.cmp(&b.path));
    files
}

pub(crate) fn safe_version(version: &str) -> Result<String, String> {
    let trimmed = version.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('.')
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
    use std::os::unix::fs::MetadataExt;
    let mut total = 0u64;
    let mut pending = vec![path.to_path_buf()];
    while let Some(current) = pending.pop() {
        if let Ok(metadata) = fs::symlink_metadata(&current) {
            total = total.saturating_add(metadata.blocks() * 512);
            if metadata.is_dir()
                && let Ok(entries) = fs::read_dir(&current)
            {
                pending.extend(entries.flatten().map(|entry| entry.path()));
            }
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::tests::targz_bytes;
    use crate::transaction::FAIL_AT;
    use std::os::unix::fs::PermissionsExt;
    use tar::EntryType;

    const EXE: &[u8] = b"MZ synthetic runtime";
    const RELEASE: &str = "v1.3.0";
    const RUNTIME: &str = "fixture-runtime";
    const ASSET: &str = "fixture-linux-FULL.tar.gz";

    struct Fixture {
        temp: tempfile::TempDir,
        store: ManagedStore,
        archive: PathBuf,
        sha256: String,
        executable_sha256: String,
    }

    fn sha(bytes: &[u8]) -> String {
        use sha2::{Digest, Sha256};
        format!("{:x}", Sha256::digest(bytes))
    }

    fn contract() -> InstallContract {
        InstallContract {
            entry_point: "start.sh".into(),
            required_files: vec!["runtime.exe".into()],
            persistent_dirs: vec!["state".into()],
            save_subpath: Some("state/saves".into()),
            ..Default::default()
        }
    }

    fn fixture_with(entries: &[(&str, EntryType, &[u8])]) -> Fixture {
        let temp = tempfile::tempdir().unwrap();
        let bytes = targz_bytes(entries);
        let archive = temp.path().join(ASSET);
        fs::write(&archive, &bytes).unwrap();
        let store = ManagedStore::new(&temp.path().join("data"));
        Fixture {
            sha256: sha(&bytes),
            executable_sha256: sha(EXE),
            temp,
            store,
            archive,
        }
    }

    fn fixture() -> Fixture {
        fixture_with(&[
            ("fixture-1.3.0/", EntryType::Directory, b""),
            (
                "fixture-1.3.0/start.sh",
                EntryType::Regular,
                b"#!/bin/sh\nexit 0\n",
            ),
            ("fixture-1.3.0/runtime.exe", EntryType::Regular, EXE),
        ])
    }

    impl Fixture {
        fn request<'a>(
            &'a self,
            contract: &'a InstallContract,
            cancel: &'a CancelToken,
        ) -> InstallRequest<'a> {
            InstallRequest {
                runtime_id: RUNTIME,
                release: RELEASE,
                archive: &self.archive,
                archive_name: ASSET,
                upstream_sha256: Some(&self.sha256),
                reviewed_sha256: Some(&self.sha256),
                executable: "runtime.exe",
                executable_sha256: Some(&self.executable_sha256),
                contract: Some(contract),
                cancel,
            }
        }

        fn data(&self) -> PathBuf {
            self.temp.path().join("data")
        }

        fn staging_is_empty(&self) -> bool {
            fs::read_dir(self.data().join(STAGING))
                .map(|entries| entries.count() == 0)
                .unwrap_or(true)
        }
    }

    #[test]
    fn install_records_separate_digests_outside_the_tree() {
        let f = fixture();
        let (contract, cancel) = (contract(), CancelToken::new());
        let installed = f.store.install(&f.request(&contract, &cancel)).unwrap();
        let root = f.store.version_dir(RUNTIME, RELEASE).unwrap();
        assert_eq!(installed.path, root);
        assert_eq!(installed.generation, Some(1));
        // The single wrapper directory was flattened.
        assert_eq!(fs::read(root.join("runtime.exe")).unwrap(), EXE);

        let record = f.store.record(RUNTIME, RELEASE).unwrap().unwrap();
        // Both matched; the reviewed pin is the independent evidence.
        assert_eq!(record.provenance, Provenance::LauncherPinned);
        assert_eq!(record.archive.sha256, f.sha256);
        assert_eq!(record.executable.path, "runtime.exe");
        assert_eq!(record.executable.sha256, sha(EXE));
        assert_ne!(record.archive.sha256, record.executable.sha256);
        assert_eq!(record.files.len(), 2);
        // Launcher records never live inside the runtime files.
        assert!(!root.join("install-provenance.json").exists());
        assert!(
            f.data()
                .join("managed-records/fixture-runtime/v1.3.0.json")
                .is_file()
        );

        // The Ready marker points at final paths and state outside the tree.
        let prepared: crate::native::PreparedInstall =
            storage::json(&root.join(READY_MARKER)).unwrap();
        assert_eq!(prepared.root, root);
        assert_eq!(prepared.entry_point, root.join("start.sh"));
        let state = f.store.state_root(&installed.installation_id);
        assert_eq!(prepared.save_dir, state.join("state/saves"));
        assert!(prepared.save_dir.is_dir());
        assert!(!prepared.save_dir.starts_with(&root));
        assert!(f.store.verify(RUNTIME, RELEASE).unwrap().healthy());
        assert!(f.staging_is_empty());
    }

    #[test]
    fn unverifiable_or_mismatched_archives_install_nothing() {
        let f = fixture();
        let (contract, cancel) = (contract(), CancelToken::new());
        let wrong: &'static str = Box::leak("0".repeat(64).into_boxed_str());
        type Case = Box<dyn Fn(&mut InstallRequest)>;
        let cases: Vec<Case> = vec![
            // A matching upstream checksum alone is not independent evidence.
            Box::new(|r| r.reviewed_sha256 = None),
            Box::new(|r| r.executable_sha256 = None),
            // A published checksum that disagrees is still a refusal.
            Box::new(|r| r.upstream_sha256 = Some(wrong)),
            Box::new(|r| r.reviewed_sha256 = Some(wrong)),
            Box::new(|r| r.executable_sha256 = Some(wrong)),
            Box::new(|r| r.executable = "missing.exe"),
            Box::new(|r| r.archive_name = "fixture.rar"),
            Box::new(|r| r.release = "../escape"),
        ];
        for (index, case) in cases.iter().enumerate() {
            let mut request = f.request(&contract, &cancel);
            case(&mut request);
            assert!(f.store.install(&request).is_err(), "case {index}");
            assert!(!f.data().join("runtimes/fixture-runtime/v1.3.0").exists());
            assert!(
                !f.data()
                    .join("managed-records/fixture-runtime")
                    .join("v1.3.0.json")
                    .exists()
            );
            assert!(f.staging_is_empty(), "case {index}");
        }
        // Reviewed archive and executable pins are enough without any
        // upstream checksum, and the record names the reviewed pin.
        let mut request = f.request(&contract, &cancel);
        request.upstream_sha256 = None;
        let installed = f.store.install(&request).unwrap();
        let record = f.store.record(RUNTIME, RELEASE).unwrap().unwrap();
        assert_eq!(record.provenance, Provenance::LauncherPinned);
        assert!(installed.path.is_dir());
    }

    #[test]
    fn a_cancelled_install_changes_nothing() {
        let f = fixture();
        let (contract, cancel) = (contract(), CancelToken::new());
        cancel.cancel();
        assert!(f.store.install(&f.request(&contract, &cancel)).is_err());
        assert!(!f.data().join("runtimes/fixture-runtime/v1.3.0").exists());
        assert!(f.staging_is_empty());
    }

    #[test]
    fn archives_cannot_supply_a_ready_marker_or_replace_an_install() {
        let forged = fixture_with(&[
            ("start.sh", EntryType::Regular, b"#!/bin/sh\n"),
            ("runtime.exe", EntryType::Regular, EXE),
            ("install-ready.json", EntryType::Regular, b"{}"),
        ]);
        let (contract, cancel) = (contract(), CancelToken::new());
        let error = forged
            .store
            .install(&forged.request(&contract, &cancel))
            .unwrap_err();
        assert!(error.contains("Ready marker"), "{error}");

        let f = fixture();
        f.store.install(&f.request(&contract, &cancel)).unwrap();
        let error = f.store.install(&f.request(&contract, &cancel)).unwrap_err();
        assert!(error.contains("already installed"), "{error}");
    }

    #[test]
    fn interrupted_installs_roll_back_completely() {
        for point in ["intent", "rename", "commit"] {
            let f = fixture();
            let (contract, cancel) = (contract(), CancelToken::new());
            FAIL_AT.with(|fail| fail.set(Some(point)));
            let result = f.store.install(&f.request(&contract, &cancel));
            FAIL_AT.with(|fail| fail.set(None));
            assert!(result.is_err(), "{point}");
            assert!(
                !f.data().join("runtimes/fixture-runtime/v1.3.0").exists(),
                "{point}"
            );
            assert!(
                f.store.record(RUNTIME, RELEASE).unwrap().is_none(),
                "{point}"
            );
            assert!(f.staging_is_empty(), "{point}");
            // A clean retry works afterwards.
            f.store.install(&f.request(&contract, &cancel)).unwrap();
        }
    }

    #[test]
    fn repair_swaps_in_a_verified_generation_and_keeps_state() {
        let f = fixture();
        let (contract, cancel) = (contract(), CancelToken::new());
        let installed = f.store.install(&f.request(&contract, &cancel)).unwrap();
        let save = prepared_save(&f, &installed);
        fs::write(save.join("slot1.sav"), b"progress").unwrap();

        // Damage a protected file.
        let exe = installed.path.join("runtime.exe");
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o644)).unwrap();
        fs::write(&exe, b"tampered").unwrap();
        fs::remove_file(installed.path.join("start.sh")).unwrap();
        let report = f.store.verify(RUNTIME, RELEASE).unwrap();
        assert_eq!(report.changed, vec!["runtime.exe".to_owned()]);
        assert_eq!(report.missing, vec!["start.sh".to_owned()]);

        let repaired = f.store.repair(&f.request(&contract, &cancel)).unwrap();
        assert_eq!(repaired.generation, Some(2));
        assert_eq!(repaired.installation_id, installed.installation_id);
        assert!(f.store.verify(RUNTIME, RELEASE).unwrap().healthy());
        assert_eq!(fs::read(&exe).unwrap(), EXE);
        let record = f.store.record(RUNTIME, RELEASE).unwrap().unwrap();
        assert!(record.repaired.is_some());
        // Saves live outside the generation and survived.
        assert_eq!(fs::read(save.join("slot1.sav")).unwrap(), b"progress");
        assert!(f.staging_is_empty());
    }

    fn prepared_save(f: &Fixture, installed: &InstalledVersion) -> PathBuf {
        f.store
            .state_root(&installed.installation_id)
            .join("state/saves")
    }

    #[test]
    fn repair_refuses_a_different_archive_and_rolls_back_on_failure() {
        let f = fixture();
        let (contract, cancel) = (contract(), CancelToken::new());
        let installed = f.store.install(&f.request(&contract, &cancel)).unwrap();
        let exe = installed.path.join("runtime.exe");
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o644)).unwrap();
        fs::write(&exe, b"tampered").unwrap();

        // A different (even validly checksummed) archive is not a repair.
        let other = targz_bytes(&[
            ("start.sh", EntryType::Regular, b"#!/bin/sh\n"),
            ("runtime.exe", EntryType::Regular, b"MZ other"),
        ]);
        let other_path = f.temp.path().join("other").join(ASSET);
        fs::create_dir_all(other_path.parent().unwrap()).unwrap();
        fs::write(&other_path, &other).unwrap();
        let other_sha = sha(&other);
        let mut request = f.request(&contract, &cancel);
        request.archive = &other_path;
        request.upstream_sha256 = Some(&other_sha);
        assert!(f.store.repair(&request).is_err());
        assert_eq!(fs::read(&exe).unwrap(), b"tampered");

        for point in ["intent", "rename", "commit"] {
            FAIL_AT.with(|fail| fail.set(Some(point)));
            let result = f.store.repair(&f.request(&contract, &cancel));
            FAIL_AT.with(|fail| fail.set(None));
            assert!(result.is_err(), "{point}");
            // Rolled back: the damaged generation and generation 1 record remain.
            assert_eq!(fs::read(&exe).unwrap(), b"tampered", "{point}");
            assert_eq!(
                f.store
                    .record(RUNTIME, RELEASE)
                    .unwrap()
                    .unwrap()
                    .generation,
                1
            );
        }
    }

    #[test]
    fn removal_is_transactional_and_keeps_state_for_reinstall() {
        let f = fixture();
        let (contract, cancel) = (contract(), CancelToken::new());
        let installed = f.store.install(&f.request(&contract, &cancel)).unwrap();
        let save = prepared_save(&f, &installed);
        fs::write(save.join("slot1.sav"), b"progress").unwrap();

        assert!(f.store.remove_version(RUNTIME, RELEASE, true).is_err());
        FAIL_AT.with(|fail| fail.set(Some("rename")));
        assert!(f.store.remove_version(RUNTIME, RELEASE, false).is_err());
        FAIL_AT.with(|fail| fail.set(None));
        assert!(installed.path.join("runtime.exe").is_file());
        assert!(f.store.record(RUNTIME, RELEASE).unwrap().is_some());

        assert!(f.store.remove_version(RUNTIME, RELEASE, false).unwrap() > 0);
        assert!(!installed.path.exists());
        assert!(f.store.record(RUNTIME, RELEASE).unwrap().is_none());
        assert!(f.store.list_versions(RUNTIME).is_empty());
        assert_eq!(fs::read(save.join("slot1.sav")).unwrap(), b"progress");

        // Reinstalling the same release reattaches the same state.
        let again = f.store.install(&f.request(&contract, &cancel)).unwrap();
        assert_eq!(again.installation_id, installed.installation_id);
        assert_eq!(fs::read(save.join("slot1.sav")).unwrap(), b"progress");
    }

    #[test]
    fn unrecorded_versions_are_listed_but_not_repairable() {
        let f = fixture();
        let legacy = f.data().join("runtimes/fixture-runtime/v1.0.0");
        fs::create_dir_all(&legacy).unwrap();
        fs::write(legacy.join("install-provenance.json"), b"{}").unwrap();
        let versions = f.store.list_versions(RUNTIME);
        assert_eq!(versions.len(), 1);
        assert_eq!(versions[0].generation, None);
        assert!(f.store.verify(RUNTIME, "v1.0.0").is_err());
        let (contract, cancel) = (contract(), CancelToken::new());
        let mut request = f.request(&contract, &cancel);
        request.release = "v1.0.0";
        assert!(f.store.repair(&request).is_err());
        assert!(legacy.join("install-provenance.json").is_file());
    }

    #[test]
    fn startup_recovery_sweeps_abandoned_staging() {
        let f = fixture();
        let abandoned = f.data().join(STAGING).join("op-2147483646-1-1-install");
        fs::create_dir_all(abandoned.join("tree")).unwrap();
        let notes = f.store.recover();
        assert!(!abandoned.exists());
        assert_eq!(notes.len(), 1);
    }

    /// Owner acceptance evidence for the managed install transaction on the
    /// real `larpcity/larp` v1.3.1 Linux/Proton FULL archive. Offline: the
    /// archive must already be downloaded and verified. Run with
    /// The single top-level `Larp/` folder is stripped. Run with
    /// `VI_REAL_ARCHIVE=/path/larp-v1.3.1-linux-linux-FULL.zip cargo test
    /// real_larp_archive -- --ignored --nocapture`. Nothing is executed.
    #[test]
    #[ignore = "needs the real upstream archive in VI_REAL_ARCHIVE"]
    fn real_larp_archive_installs_verifies_repairs_and_removes() {
        const ARCHIVE_PIN: &str =
            "f290cb841ea9287383e3ba559795ff3d44477ae27f0ca99d64f7c9e738be999e";
        const EXE_PIN: &str = "d3ca942e2c0905c43d046448eab7c949ab3c6d0372744a6db6a99087bf6b7a55";
        const NAME: &str = "larp-v1.3.1-linux-linux-FULL.zip";
        let archive = PathBuf::from(std::env::var_os("VI_REAL_ARCHIVE").expect("VI_REAL_ARCHIVE"));
        let temp = tempfile::tempdir().unwrap();
        let store = ManagedStore::new(temp.path());
        let cancel = CancelToken::new();
        let request = |reviewed: &'static str, exe: &'static str| InstallRequest {
            runtime_id: "larpcity-larp",
            release: "v1.3.1",
            archive: &archive,
            archive_name: NAME,
            upstream_sha256: None,
            reviewed_sha256: Some(reviewed),
            executable: "bin/larp.exe",
            executable_sha256: Some(exe),
            contract: None,
            cancel: &cancel,
        };

        // A wrong reviewed archive pin or executable pin is refused and leaves nothing behind.
        let wrong = "0".repeat(64);
        let wrong: &'static str = Box::leak(wrong.into_boxed_str());
        assert!(store.install(&request(wrong, EXE_PIN)).is_err());
        assert!(store.install(&request(ARCHIVE_PIN, wrong)).is_err());
        assert!(store.record("larpcity-larp", "v1.3.1").unwrap().is_none());

        let started = std::time::Instant::now();
        let installed = store.install(&request(ARCHIVE_PIN, EXE_PIN)).unwrap();
        println!(
            "install: {:?} generation {:?} in {:?}",
            installed.path,
            installed.generation,
            started.elapsed()
        );
        let record = store.record("larpcity-larp", "v1.3.1").unwrap().unwrap();
        println!("record: {} files", record.files.len());
        assert!(store.verify("larpcity-larp", "v1.3.1").unwrap().healthy());
        assert_eq!(
            crate::adapters::hash_file(&installed.path.join("bin/larp.exe")).unwrap(),
            EXE_PIN
        );
        // A second install of the same release is refused.
        assert!(store.install(&request(ARCHIVE_PIN, EXE_PIN)).is_err());

        // Damage two files; verify reports them and repair restores the recorded bytes.
        fs::write(installed.path.join("README.txt"), b"tampered").unwrap();
        fs::remove_file(installed.path.join("bin/D3D12/D3D12Core.dll")).unwrap();
        let damaged = store.verify("larpcity-larp", "v1.3.1").unwrap();
        println!(
            "damaged: missing {:?} changed {:?}",
            damaged.missing, damaged.changed
        );
        assert!(!damaged.healthy());
        let repaired = store.repair(&request(ARCHIVE_PIN, EXE_PIN)).unwrap();
        assert_eq!(repaired.generation, Some(2));
        assert!(store.verify("larpcity-larp", "v1.3.1").unwrap().healthy());

        let bytes = store
            .remove_version("larpcity-larp", "v1.3.1", false)
            .unwrap();
        println!("removed {bytes} bytes");
        assert!(!installed.path.exists());
        assert!(store.record("larpcity-larp", "v1.3.1").unwrap().is_none());
    }
}

//! Runtime registry.
//!
//! A runtime descriptor (identity, launch recipe, pins) is separate from an
//! installation (where those files actually live). Several installations of
//! one runtime can coexist; exactly one is active for launching.
//!
//! Trust is assigned by the launcher from where a descriptor came from. A
//! manifest cannot declare itself trusted.

use crate::adapters::Adapter;
use crate::storage;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::ops::Deref;
use std::path::{Path, PathBuf};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeSummary<'a> {
    #[serde(flatten)]
    pub view: crate::adapters::RuntimeView<'a>,
    pub trust: Trust,
    pub origin: Origin,
    pub distribution: crate::native::Distribution,
    pub version: &'a str,
    pub root: String,
    /// Launcher-derived contract: installation identity, contract source,
    /// declared capabilities, protected paths and lifecycle eligibility.
    pub contract: crate::contract::RuntimeContract,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallationView {
    pub installation_id: crate::contract::InstallationId,
    pub runtime_id: String,
    pub version: String,
    pub root: String,
    pub origin: Origin,
    pub source: crate::contract::ContractSource,
    pub active: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
    /// Owned by the user or another tool. Never deleted by the launcher.
    #[default]
    External,
    /// Under the launcher's own data directory.
    Managed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Trust {
    /// Shipped with the launcher.
    Official,
    /// Imported from a previous VI Launcher setup.
    Legacy,
    /// Supplied by the user.
    User,
}

#[derive(Clone)]
pub struct Runtime {
    pub adapter: Adapter,
    pub root: PathBuf,
    pub origin: Origin,
    pub trust: Trust,
    pub version: String,
    /// Legacy customized wrapper layout vs a clean upstream managed install.
    pub distribution: crate::native::Distribution,
    /// Persisted identifier from `installations.json`, set by discovery.
    pub installation: Option<crate::contract::InstallationId>,
}

impl Deref for Runtime {
    type Target = Adapter;

    fn deref(&self) -> &Adapter {
        &self.adapter
    }
}

impl Runtime {
    pub fn path(&self, relative: &str) -> PathBuf {
        self.root.join(relative)
    }

    fn same_installation(&self, id: &str, root: &Path) -> bool {
        self.id == id && self.root == root
    }

    /// Stable identifier for this installation: the persisted one when
    /// discovery assigned it, otherwise the derivation it would be seeded with.
    pub fn installation_id(&self) -> crate::contract::InstallationId {
        self.installation.clone().unwrap_or_else(|| {
            crate::contract::InstallationId::derive(&self.id, self.origin, &self.root)
        })
    }

    pub fn contract_source(&self) -> crate::contract::ContractSource {
        crate::contract::ContractSource::of(self.trust, self.origin)
    }
}

/// What the user has accepted for a runtime installation. Official reviewed
/// runtimes only accept the pinned executable; legacy/user runtimes may also
/// accept a changed wrapper, because the user owns those files.
#[derive(Clone, Copy, Debug, Default)]
pub struct Acceptance<'a> {
    pub exe_digest: Option<&'a str>,
    pub wrapper_digest: Option<&'a str>,
    pub allow_wrapper_change: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Accepted {
    pub sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wrapper_sha256: Option<String>,
    pub at: u64,
}

/// How many earlier selections per runtime are kept for rollback.
const HISTORY: usize = 8;

/// `registry.json` from schema 3: the single authority for which installation
/// of each runtime is active. Acceptance and settings moved to
/// `installations.json`; `active-versions.json` was folded in here.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RegistryState {
    #[serde(default = "legacy_registry_version")]
    pub version: u32,
    /// Active installation per runtime ID.
    pub active: BTreeMap<String, crate::contract::InstallationId>,
    /// Earlier active installations per runtime ID, newest first.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub history: BTreeMap<String, Vec<crate::contract::InstallationId>>,
    /// Unknown top-level fields written by a newer launcher are preserved.
    #[serde(flatten)]
    pub extra: BTreeMap<String, serde_json::Value>,
}

/// `registry.json` schemas 1 and 2, read only by the dataset-3 migration.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LegacyRegistryState {
    pub version: u32,
    pub active: BTreeMap<String, PathBuf>,
    pub accepted: BTreeMap<String, Accepted>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, serde_json::Value>,
}

/// Current registry schema.
pub const REGISTRY_VERSION: u32 = 3;

fn legacy_registry_version() -> u32 {
    1
}

impl Default for RegistryState {
    fn default() -> Self {
        Self {
            version: REGISTRY_VERSION,
            active: BTreeMap::new(),
            history: BTreeMap::new(),
            extra: BTreeMap::new(),
        }
    }
}

impl RegistryState {
    pub fn load(path: &Path) -> Result<Self, String> {
        match storage::json::<Self>(path) {
            Ok(state) => {
                if state.version < REGISTRY_VERSION {
                    return Err(format!(
                        "{} uses registry schema {}; it must be migrated before use. The file was not changed.",
                        path.display(),
                        state.version
                    ));
                }
                if state.version > REGISTRY_VERSION {
                    return Err(format!(
                        "{} uses registry schema {}; this launcher supports up to {}. Update VI Launcher. The file was not changed.",
                        path.display(),
                        state.version,
                        REGISTRY_VERSION
                    ));
                }
                Ok(state)
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(format!(
                "Cannot read {}: {error}. The file was not changed.",
                path.display()
            )),
        }
    }
}

pub struct Descriptor {
    pub adapter: Adapter,
    pub trust: Trust,
}

/// Loads user descriptors from `<config>/runtimes/*.json` and imported ones
/// from `<config>/runtimes/legacy/*.json`. Trust is assigned here, never read
/// from the manifest. Invalid, path-escaping or reserved-environment
/// descriptors are skipped so one bad file cannot block startup or inject
/// launcher-affecting variables.
pub fn user_descriptors(config: &Path) -> Vec<Descriptor> {
    let mut descriptors = vec![];
    for (dir, trust) in [
        (config.join("runtimes"), Trust::User),
        (config.join("runtimes/legacy"), Trust::Legacy),
    ] {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten().take(100) {
            if !entry.file_type().is_ok_and(|kind| kind.is_file()) {
                continue;
            }
            let path = entry.path();
            if !path
                .extension()
                .is_some_and(|extension| extension == "json")
            {
                continue;
            }
            let Ok(mut adapter) = storage::json::<Adapter>(&path) else {
                continue;
            };
            if adapter.version == 0
                || adapter.version > crate::adapters::MANIFEST_VERSION
                || !storage::id(&adapter.id)
            {
                continue;
            }
            adapter.normalize();
            if crate::adapters::validate_user_descriptor(&adapter).is_err() {
                continue;
            }
            descriptors.push(Descriptor { adapter, trust });
        }
    }
    descriptors
}

pub struct Registry {
    installations: Vec<Runtime>,
    state: RegistryState,
    records: crate::installations::Installations,
    state_path: PathBuf,
    /// `installations.json` needs saving (new records or resolved ownership).
    dirty: bool,
}

/// A runtime whose selected installation was not found.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MissingActive {
    pub runtime_id: String,
    /// Where the selected installation was recorded.
    pub root: String,
    /// The installation launches use instead.
    pub using: String,
}

/// Installation details for one that is no longer found where its record
/// says. Its data is kept; it can be relocated or remains detached.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DetachedView {
    pub installation_id: crate::contract::InstallationId,
    pub runtime_id: String,
    pub root: String,
    pub origin: Origin,
    pub backups: usize,
    pub accepted: bool,
}

impl Registry {
    /// Discovers installations of every descriptor in its runtime roots, plus
    /// managed installations below the launcher data directory.
    ///
    /// Reviewed and legacy descriptors are found in every runtime root. A
    /// user descriptor applies to a root that already has its record and to
    /// the folder `importing` names. It is looked for in every root only
    /// while one of its recorded installations is missing, so a moved copy
    /// can be found and relocated, or when the runtime has no record at all
    /// (data from before installation records). So importing one runtime's
    /// folder never registers another runtime that has files there.
    #[allow(clippy::too_many_arguments)]
    pub fn discover(
        descriptors: &[Descriptor],
        runtime_roots: &[PathBuf],
        managed_root: &Path,
        state: RegistryState,
        records: crate::installations::Installations,
        backups: &[crate::installations::BackupSource],
        state_path: PathBuf,
        importing: Option<(&str, &Path)>,
    ) -> Self {
        let mut installations: Vec<Runtime> = vec![];
        let mut push = |runtime: Runtime| {
            if !installations
                .iter()
                .any(|item| item.same_installation(&runtime.id, &runtime.root))
            {
                installations.push(runtime);
            }
        };
        for descriptor in descriptors {
            let id = descriptor.adapter.id.as_str();
            let present = |root: &Path| {
                root.join(&descriptor.adapter.wrapper).is_file()
                    || root.join(&descriptor.adapter.binary).is_file()
            };
            let own: Vec<_> = records
                .records
                .values()
                .filter(|record| record.runtime_id == id)
                .collect();
            let search_everywhere = if own.is_empty() {
                importing.is_none_or(|(importing, _)| importing != id)
            } else {
                own.iter()
                    .any(|record| record.origin == Origin::External && !present(&record.root))
            };
            for root in runtime_roots {
                let installed = present(root);
                let applies = descriptor.trust != Trust::User
                    || search_everywhere
                    || records.find(id, root).is_some()
                    || importing == Some((id, root.as_path()));
                if installed && applies {
                    push(Runtime {
                        installation: None,
                        adapter: descriptor.adapter.clone(),
                        root: root.clone(),
                        origin: Origin::External,
                        trust: descriptor.trust,
                        distribution: crate::native::Distribution::Legacy,
                        version: descriptor
                            .adapter
                            .release
                            .clone()
                            .unwrap_or_else(|| descriptor.adapter.revision.clone()),
                    });
                }
            }
        }
        // Managed layout: <data>/runtimes/<id>/<version>/manifest.json
        if let Ok(entries) = std::fs::read_dir(managed_root) {
            for entry in entries.flatten().take(100) {
                if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                    continue;
                }
                let Ok(versions) = std::fs::read_dir(entry.path()) else {
                    continue;
                };
                for version in versions.flatten().take(50) {
                    if !version.file_type().is_ok_and(|kind| kind.is_dir()) {
                        continue;
                    }
                    // A launcher install record means the release was
                    // installed from a verified archive for a bundled
                    // reviewed descriptor; it uses that descriptor, never a
                    // file inside the installation.
                    let runtime_id = entry.file_name().to_string_lossy().into_owned();
                    let release = version.file_name().to_string_lossy().into_owned();
                    if let Some(data) = managed_root.parent()
                        && crate::managed::ManagedStore::new(data)
                            .record(&runtime_id, &release)
                            .ok()
                            .flatten()
                            .is_some()
                    {
                        if let Some(reviewed) = descriptors.iter().find(|descriptor| {
                            descriptor.trust == Trust::Official
                                && descriptor.adapter.id == runtime_id
                        }) {
                            push(Runtime {
                                installation: None,
                                adapter: reviewed.adapter.clone(),
                                root: version.path(),
                                origin: Origin::Managed,
                                trust: Trust::Official,
                                distribution: crate::native::Distribution::Upstream,
                                version: release,
                            });
                        }
                        continue;
                    }
                    let manifest = version.path().join("manifest.json");
                    let Ok(mut adapter) = storage::json::<Adapter>(&manifest) else {
                        continue;
                    };
                    // Apply the same schema guards as user descriptors so a
                    // manifest from a newer launcher is skipped, not
                    // normalized by this build.
                    if adapter.version == 0
                        || adapter.version > crate::adapters::MANIFEST_VERSION
                        || !storage::id(&adapter.id)
                        || adapter.id != entry.file_name().to_string_lossy()
                    {
                        continue;
                    }
                    adapter.normalize();
                    // A managed manifest is as untrusted as a user descriptor:
                    // the same path and environment rules apply.
                    if crate::adapters::validate_user_descriptor(&adapter).is_err() {
                        continue;
                    }
                    push(Runtime {
                        installation: None,
                        adapter,
                        root: version.path(),
                        origin: Origin::Managed,
                        trust: Trust::User,
                        distribution: crate::native::Distribution::Upstream,
                        version: version.file_name().to_string_lossy().into_owned(),
                    });
                }
            }
        }
        installations.sort_by(|a, b| a.id.cmp(&b.id).then_with(|| a.root.cmp(&b.root)));
        let mut records = records;
        let digests: Vec<Box<dyn Fn() -> Option<String>>> = installations
            .iter()
            .map(|runtime| {
                let executable = runtime.path(&runtime.binary);
                Box::new(move || crate::adapters::hash_file(&executable).ok())
                    as Box<dyn Fn() -> Option<String>>
            })
            .collect();
        let discovered: Vec<crate::installations::Discovered> = installations
            .iter()
            .zip(&digests)
            .map(|(runtime, digest)| crate::installations::Discovered {
                runtime_id: &runtime.id,
                profile: &runtime.profile,
                origin: runtime.origin,
                root: &runtime.root,
                executable: digest.as_ref(),
            })
            .collect();
        let (ids, dirty) = records.reconcile(&discovered, backups);
        drop(discovered);
        for (runtime, id) in installations.iter_mut().zip(ids) {
            runtime.installation = Some(id);
        }
        Self {
            installations,
            state,
            records,
            state_path,
            dirty,
        }
    }

    fn records_path(&self) -> PathBuf {
        self.state_path
            .with_file_name(crate::installations::INSTALLATIONS)
    }

    /// Writes `installations.json` if discovery added records or resolved
    /// legacy ownership.
    pub fn persist(&mut self) -> Result<(), String> {
        if self.dirty {
            let path = self.records_path();
            self.records.save(&path)?;
            self.dirty = false;
        }
        Ok(())
    }

    fn save_records(&mut self) -> Result<(), String> {
        let path = self.records_path();
        self.records.save(&path)?;
        self.dirty = false;
        Ok(())
    }

    pub fn record(
        &self,
        id: &crate::contract::InstallationId,
    ) -> Option<&crate::installations::InstallationRecord> {
        self.records.records.get(id)
    }

    /// The installation a backup belongs to, by the same rule that assigns
    /// backups when the launcher starts. `None` for shared or legacy backups.
    /// `data` is the launcher data directory, which holds modded state.
    pub fn backup_owner(
        &self,
        backup: &crate::storage::Backup,
        data: &Path,
    ) -> Option<crate::contract::InstallationId> {
        let mod_state =
            crate::storage::canonical_or_given(&data.join(crate::mods::deploy::MOD_STATE));
        let profiles: std::collections::BTreeSet<(&str, &str)> = self
            .installations
            .iter()
            .map(|runtime| (runtime.id.as_str(), runtime.profile.as_str()))
            .collect();
        let source = crate::installations::BackupSource {
            id: &backup.id,
            profile: &backup.profile,
            root: backup.root.as_deref().map(Path::new),
            mod_state: Some(&mod_state),
        };
        self.records.backup_owner(&source, &profiles)
    }

    /// Runtimes whose selected installation was not found, with the
    /// installation used instead. Launching falls back to a present
    /// installation; this lets the UI say so instead of switching silently.
    pub fn missing_active(&self) -> Vec<MissingActive> {
        let active = self.active();
        self.state
            .active
            .iter()
            .filter(|(_, id)| self.find(id).is_none())
            .filter_map(|(runtime_id, id)| {
                let record = self.records.records.get(id)?;
                let using = active.iter().find(|runtime| &runtime.id == runtime_id)?;
                Some(MissingActive {
                    runtime_id: runtime_id.clone(),
                    root: record.root.display().to_string(),
                    using: using.root.display().to_string(),
                })
            })
            .collect()
    }

    /// Records whose installation was not found at their root.
    pub fn detached(&self) -> Vec<DetachedView> {
        self.records
            .records
            .iter()
            .filter(|(id, _)| {
                !self
                    .installations
                    .iter()
                    .any(|runtime| runtime.installation.as_ref() == Some(id))
            })
            .map(|(id, record)| DetachedView {
                installation_id: id.clone(),
                runtime_id: record.runtime_id.clone(),
                root: record.root.display().to_string(),
                origin: record.origin,
                backups: record.backups.len(),
                accepted: record.accepted.is_some(),
            })
            .collect()
    }

    fn find(&self, id: &crate::contract::InstallationId) -> Option<&Runtime> {
        self.installations
            .iter()
            .find(|runtime| runtime.installation.as_ref() == Some(id))
    }

    /// One active installation per runtime ID. A saved selection wins when it
    /// still exists; otherwise the first installation in root order is used.
    pub fn active(&self) -> Vec<Runtime> {
        let mut active: Vec<Runtime> = vec![];
        for runtime in &self.installations {
            if active.iter().any(|item| item.id == runtime.id) {
                continue;
            }
            let chosen = self
                .state
                .active
                .get(&runtime.id)
                .and_then(|id| self.find(id))
                .filter(|item| item.id == runtime.id)
                .unwrap_or(runtime);
            active.push(chosen.clone());
        }
        active
    }

    pub fn installations(&self) -> &[Runtime] {
        &self.installations
    }

    /// One row per installation for the UI, marking the active ones.
    pub fn installation_views(&self, active: &[Runtime]) -> Vec<InstallationView> {
        self.installations
            .iter()
            .map(|item| InstallationView {
                installation_id: item.installation_id(),
                runtime_id: item.id.clone(),
                version: item.version.clone(),
                root: item.root.display().to_string(),
                origin: item.origin,
                source: item.contract_source(),
                active: active
                    .iter()
                    .any(|selected| selected.id == item.id && selected.root == item.root),
            })
            .collect()
    }

    #[cfg(test)]
    pub fn state(&self) -> &RegistryState {
        &self.state
    }

    /// Executable acceptance of one installation. Never shared between
    /// installations of the same runtime.
    pub fn accepted(&self, runtime: &Runtime) -> Option<&Accepted> {
        self.record(&runtime.installation_id())?.accepted.as_ref()
    }

    pub fn save(&self) -> Result<(), String> {
        self.write_state(&self.state)
    }

    fn write_state(&self, state: &RegistryState) -> Result<(), String> {
        let parent = self
            .state_path
            .parent()
            .ok_or("Registry path has no parent directory")?;
        storage::private_dir(parent).map_err(|error| error.to_string())?;
        storage::write_json(&self.state_path, state).map_err(|error| error.to_string())
    }

    /// Writes a change to both the selection and the records. The selection
    /// is written first: an interruption between the two writes leaves a
    /// record that nothing selects, which the user can act on again, never a
    /// selection that names a removed record. Memory follows each write that
    /// succeeded, so it always matches the files.
    fn commit(
        &mut self,
        state: RegistryState,
        mut records: crate::installations::Installations,
    ) -> Result<(), String> {
        self.write_state(&state)?;
        self.state = state;
        records.save(&self.records_path())?;
        self.records = records;
        self.dirty = false;
        Ok(())
    }

    /// Makes an installation active and remembers the previous one for
    /// rollback. The registry is the only active-installation record.
    pub fn select(&mut self, id: &str, root: &Path) -> Result<(), String> {
        let installation = self
            .installations
            .iter()
            .find(|item| item.id == id && item.root == root)
            .map(Runtime::installation_id)
            .ok_or("That runtime installation is not registered")?;
        let previous = self
            .state
            .active
            .insert(id.to_owned(), installation.clone());
        if let Some(previous) = previous.filter(|previous| *previous != installation) {
            let history = self.state.history.entry(id.to_owned()).or_default();
            history.retain(|item| *item != previous && *item != installation);
            history.insert(0, previous);
            history.truncate(HISTORY);
        }
        self.save()
    }

    /// Switches back to the most recent earlier installation that is still
    /// present. Returns its root, or `None` if there is nothing to go back to.
    /// The engine selects [`Registry::rollback_target`] itself so the
    /// installation events surround the write.
    #[cfg(test)]
    pub fn rollback(&mut self, id: &str) -> Result<Option<PathBuf>, String> {
        let Some(target) = self.rollback_target(id) else {
            return Ok(None);
        };
        let root = target.root.clone();
        self.select(id, &root)?;
        Ok(Some(root))
    }

    /// The installation [`Registry::rollback`] would switch to.
    pub fn rollback_target(&self, id: &str) -> Option<&Runtime> {
        self.state
            .history
            .get(id)?
            .iter()
            .find_map(|candidate| self.find(candidate))
    }

    pub fn accept(
        &mut self,
        runtime: &Runtime,
        sha256: &str,
        wrapper_sha256: Option<String>,
    ) -> Result<(), String> {
        if sha256.is_empty() {
            return Err("Cannot accept an empty executable digest".into());
        }
        let id = runtime.installation_id();
        let record = self
            .records
            .records
            .get_mut(&id)
            .ok_or("That runtime installation is not registered")?;
        record.accepted = Some(Accepted {
            sha256: sha256.to_owned(),
            wrapper_sha256,
            at: storage::now(),
        });
        self.save_records()
    }

    /// Settings saved for one installation, if any.
    pub fn settings(&self, runtime: &Runtime) -> Option<&crate::adapters::Settings> {
        self.record(&runtime.installation_id())?.settings.as_ref()
    }

    pub fn set_settings(
        &mut self,
        runtime: &Runtime,
        settings: crate::adapters::Settings,
    ) -> Result<(), String> {
        let id = runtime.installation_id();
        let record = self
            .records
            .records
            .get_mut(&id)
            .ok_or("That runtime installation is not registered")?;
        if record.settings.as_ref() == Some(&settings) {
            return Ok(());
        }
        record.settings = Some(settings);
        self.save_records()
    }

    /// Moves a detached record's identity, settings, backups and history to
    /// the installation now discovered at another folder. See
    /// [`crate::installations::Installations::relocate`].
    pub fn relocate(
        &mut self,
        detached: &crate::contract::InstallationId,
        current: &crate::contract::InstallationId,
    ) -> Result<crate::installations::Relocation, String> {
        let target = self
            .find(current)
            .ok_or("The new location is not a discovered installation")?;
        let executable = crate::adapters::hash_file(&target.path(&target.binary)).ok();
        let reviewed = target.binary_hash.clone();
        let runtime_id = target.id.clone();
        let attached: std::collections::BTreeSet<_> = self
            .installations
            .iter()
            .map(Runtime::installation_id)
            .collect();
        let mut records = self.records.clone();
        let relocation = records.relocate(
            detached,
            current,
            &attached,
            executable.as_deref(),
            Some(&reviewed),
        )?;
        // Selections that named the temporary record now name the original.
        let mut state = self.state.clone();
        if state.active.get(&runtime_id) == Some(current) {
            state.active.insert(runtime_id.clone(), detached.clone());
        }
        if let Some(history) = state.history.get_mut(&runtime_id) {
            history.retain(|item| item != current);
        }
        self.commit(state, records)?;
        for runtime in &mut self.installations {
            if runtime.installation.as_ref() == Some(current) {
                runtime.installation = Some(detached.clone());
            }
        }
        Ok(relocation)
    }

    /// Removes the record of an installation that was not found: its
    /// identity, settings, acceptance, selection and history. Its backups
    /// stay on disk without an owner. No file changes.
    pub fn forget_installation(
        &mut self,
        id: &crate::contract::InstallationId,
    ) -> Result<(), String> {
        if self.find(id).is_some() {
            return Err("Only a missing installation can be forgotten".into());
        }
        let mut records = self.records.clone();
        let record = records
            .records
            .remove(id)
            .ok_or("That installation is not recorded")?;
        records.unassigned.backups.extend(record.backups);
        let mut state = self.state.clone();
        state.active.retain(|_, active| active != id);
        for history in state.history.values_mut() {
            history.retain(|item| item != id);
        }
        self.commit(state, records)
    }

    /// Removes the selection, rollback history and executable acceptance of
    /// a runtime's installations. Runtime files are never touched, whether
    /// the installation is external or managed, and records are kept.
    ///
    /// Records are written first so that an interruption never leaves an
    /// acceptance the user revoked. No record is removed, so the selection
    /// cannot name a missing one.
    pub fn forget(&mut self, id: &str) -> Result<(), String> {
        self.state.active.remove(id);
        self.state.history.remove(id);
        for record in self.records.records.values_mut() {
            if record.runtime_id == id {
                record.accepted = None;
            }
        }
        self.records.unassigned.accepted.remove(id);
        self.save_records()?;
        self.save()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn descriptor(id: &str) -> Adapter {
        let mut adapter = crate::adapters::roster(false)
            .into_iter()
            .find(|adapter| adapter.id == id)
            .unwrap();
        adapter.id = id.into();
        adapter
    }

    /// Discovery with an empty installation document and no backups.
    fn discover(
        descriptors: &[Descriptor],
        roots: &[PathBuf],
        managed: &Path,
        state: RegistryState,
        state_path: PathBuf,
    ) -> Registry {
        Registry::discover(
            descriptors,
            roots,
            managed,
            state,
            crate::installations::Installations::default(),
            &[],
            state_path,
            None,
        )
    }

    fn install(root: &Path, adapter: &Adapter) {
        let wrapper = root.join(&adapter.wrapper);
        fs::create_dir_all(wrapper.parent().unwrap()).unwrap();
        fs::write(wrapper, b"fixture").unwrap();
    }

    #[test]
    fn multiple_installations_coexist_and_selection_is_persisted() {
        let temp = tempfile::tempdir().unwrap();
        let first = temp.path().join("first");
        let second = temp.path().join("second");
        let adapter = descriptor("cnf-v117-amd");
        install(&first, &adapter);
        install(&second, &adapter);
        let state_path = temp.path().join("app/registry.json");
        let registry = discover(
            &[Descriptor {
                adapter,
                trust: Trust::Official,
            }],
            &[first.clone(), second.clone()],
            &temp.path().join("managed"),
            RegistryState::default(),
            state_path.clone(),
        );
        assert_eq!(registry.installations.len(), 2);
        assert_eq!(registry.active().len(), 1);
        assert_eq!(registry.active()[0].root, first);
        assert_eq!(registry.active()[0].trust, Trust::Official);
        assert_eq!(registry.active()[0].origin, Origin::External);

        let mut registry = registry;
        registry.select("cnf-v117-amd", &second).unwrap();
        let reloaded = discover(
            &[],
            &[first.clone(), second.clone()],
            &temp.path().join("managed"),
            RegistryState::load(&state_path).unwrap(),
            state_path,
        );
        // No descriptors means no installations; the saved state stays valid.
        assert!(reloaded.active().is_empty());
    }

    #[test]
    fn managed_versions_are_separate_and_forgetting_never_deletes_files() {
        let temp = tempfile::tempdir().unwrap();
        let adapter = descriptor("cnf-v117-amd");
        let managed = temp.path().join("managed");
        for version in ["1.0.0", "2.0.0"] {
            let dir = managed.join(&adapter.id).join(version);
            fs::create_dir_all(&dir).unwrap();
            fs::write(
                dir.join("manifest.json"),
                include_str!("../adapters/cnf-v117-amd.json"),
            )
            .unwrap();
            fs::write(dir.join("runtime.bin"), b"managed").unwrap();
        }
        let state_path = temp.path().join("registry.json");
        let mut registry = discover(&[], &[], &managed, RegistryState::default(), state_path);
        assert_eq!(registry.installations.len(), 2);
        assert_eq!(registry.active().len(), 1);
        assert_eq!(registry.active()[0].origin, Origin::Managed);
        assert_eq!(registry.active()[0].version, "1.0.0");
        let second = registry.installations[1].root.clone();
        registry.select(&adapter.id, &second).unwrap();
        assert_eq!(registry.active()[0].version, "2.0.0");
        registry.forget(&adapter.id).unwrap();
        assert!(second.join("runtime.bin").is_file());
        let active = registry.active();
        assert!(registry.accepted(&active[0]).is_none());
    }

    #[test]
    fn managed_manifests_obey_the_user_descriptor_rules() {
        let temp = tempfile::tempdir().unwrap();
        let managed = temp.path().join("managed");
        let write = |id: &str, version: &str, edit: &dyn Fn(&mut serde_json::Value)| {
            let mut value: serde_json::Value =
                serde_json::from_str(include_str!("../adapters/cnf-v117-amd.json")).unwrap();
            value["id"] = id.into();
            edit(&mut value);
            let dir = managed.join(id).join(version);
            fs::create_dir_all(&dir).unwrap();
            fs::write(
                dir.join("manifest.json"),
                serde_json::to_vec(&value).unwrap(),
            )
            .unwrap();
        };
        write("plain", "1", &|_| {});
        write("escape", "1", &|value| {
            value["wrapper"] = "../../outside.sh".into()
        });
        write("preload", "1", &|value| {
            value["fixedEnv"] = serde_json::json!({"LD_PRELOAD": "/tmp/x.so"});
        });
        write("absolute", "1", &|value| {
            value["savePath"] = "/home/user/saves".into()
        });
        let registry = discover(
            &[],
            &[],
            &managed,
            RegistryState::default(),
            temp.path().join("registry.json"),
        );
        let ids: Vec<_> = registry
            .installations()
            .iter()
            .map(|item| item.id.as_str())
            .collect();
        assert_eq!(ids, ["plain"]);
        let only = &registry.installations()[0];
        assert_eq!(only.trust, Trust::User);
        assert_eq!(
            only.contract_source(),
            crate::contract::ContractSource::Managed
        );
    }

    #[test]
    fn installation_views_carry_stable_distinct_ids_and_sources() {
        let temp = tempfile::tempdir().unwrap();
        let first = temp.path().join("first");
        let second = temp.path().join("second");
        let adapter = descriptor("cnf-v117-amd");
        install(&first, &adapter);
        install(&second, &adapter);
        let discover = || {
            discover(
                &[Descriptor {
                    adapter: adapter.clone(),
                    trust: Trust::Official,
                }],
                &[first.clone(), second.clone()],
                &temp.path().join("managed"),
                RegistryState::default(),
                temp.path().join("registry.json"),
            )
        };
        let registry = discover();
        let views = registry.installation_views(&registry.active());
        assert_eq!(views.len(), 2);
        assert_ne!(views[0].installation_id, views[1].installation_id);
        assert!(views.iter().all(|view| {
            view.installation_id.runtime_id() == "cnf-v117-amd"
                && view.source == crate::contract::ContractSource::Reviewed
        }));
        // Identity is derived, not stored: a restart yields the same IDs.
        let again = discover();
        let ids = |views: Vec<InstallationView>| {
            views
                .into_iter()
                .map(|view| view.installation_id)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            ids(again.installation_views(&again.active())),
            ids(registry.installation_views(&registry.active()))
        );
        let json = serde_json::to_value(&views[0]).unwrap();
        assert!(
            json["installationId"]
                .as_str()
                .unwrap()
                .starts_with("cnf-v117-amd.")
        );
        assert_eq!(json["source"], "reviewed");
    }

    #[test]
    fn a_legacy_registry_is_left_to_the_migration_and_never_rewritten() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("registry.json");
        let fixture = include_str!("../fixtures/v0.5.0-alpha.1/registry.json");
        fs::write(&path, fixture).unwrap();
        // Schema 1 and 2 registries are migrated by dataset 3 before the
        // engine reads them; a direct load refuses rather than guessing.
        assert!(RegistryState::load(&path).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), fixture);
        let legacy: LegacyRegistryState = storage::json(&path).unwrap();
        for (id, root) in &legacy.active {
            let derived = crate::contract::InstallationId::derive(id, Origin::External, root);
            assert_eq!(derived.runtime_id(), id);
        }
    }

    fn two_installations(temp: &Path) -> (Registry, PathBuf, PathBuf) {
        let first = temp.join("first");
        let second = temp.join("second");
        let adapter = descriptor("cnf-v117-amd");
        install(&first, &adapter);
        install(&second, &adapter);
        let registry = discover(
            &[Descriptor {
                adapter,
                trust: Trust::Official,
            }],
            &[first.clone(), second.clone()],
            &temp.join("managed"),
            RegistryState::default(),
            temp.join("app/registry.json"),
        );
        (registry, first, second)
    }

    #[test]
    fn acceptance_belongs_to_one_installation_and_is_resettable() {
        let temp = tempfile::tempdir().unwrap();
        let (mut registry, _, _) = two_installations(temp.path());
        let [first, second] = registry.installations().to_vec().try_into().ok().unwrap();
        registry.accept(&first, &"a".repeat(64), None).unwrap();
        assert_eq!(
            registry.accepted(&first).map(|item| item.sha256.as_str()),
            Some("a".repeat(64).as_str())
        );
        // The other installation of the same runtime is not accepted.
        assert!(registry.accepted(&second).is_none());
        // Acceptance is persisted in installations.json, not the registry.
        let records =
            crate::installations::Installations::load(&temp.path().join("app/installations.json"))
                .unwrap();
        assert!(records.records[&first.installation_id()].accepted.is_some());
        registry.forget("cnf-v117-amd").unwrap();
        assert!(registry.accepted(&first).is_none());
    }

    #[test]
    fn wrapper_acceptance_is_digest_bound_and_optional() {
        let temp = tempfile::tempdir().unwrap();
        let (mut registry, _, _) = two_installations(temp.path());
        let first = registry.installations()[0].clone();
        let wrapper = "b".repeat(64);
        registry
            .accept(&first, &"a".repeat(64), Some(wrapper.clone()))
            .unwrap();
        let accepted = registry.accepted(&first).unwrap();
        assert_eq!(accepted.wrapper_sha256.as_deref(), Some(wrapper.as_str()));
        assert_ne!(
            accepted.wrapper_sha256.as_deref(),
            Some("c".repeat(64).as_str())
        );
    }

    #[test]
    fn the_registry_records_selection_history_and_rolls_back() {
        let temp = tempfile::tempdir().unwrap();
        let (mut registry, first, second) = two_installations(temp.path());
        assert_eq!(registry.rollback("cnf-v117-amd").unwrap(), None);
        registry.select("cnf-v117-amd", &first).unwrap();
        registry.select("cnf-v117-amd", &second).unwrap();
        assert_eq!(registry.active()[0].root, second);
        assert_eq!(
            registry.rollback("cnf-v117-amd").unwrap(),
            Some(first.clone())
        );
        assert_eq!(registry.active()[0].root, first);
        // Rolling back again returns to the other one.
        assert_eq!(
            registry.rollback("cnf-v117-amd").unwrap(),
            Some(second.clone())
        );
        let saved = RegistryState::load(&temp.path().join("app/registry.json")).unwrap();
        assert_eq!(saved.version, REGISTRY_VERSION);
        assert_eq!(
            saved.active["cnf-v117-amd"],
            registry.active()[0].installation_id()
        );
        assert_eq!(saved.history["cnf-v117-amd"].len(), 1);
    }

    #[test]
    fn settings_are_kept_per_installation() {
        let temp = tempfile::tempdir().unwrap();
        let (mut registry, _, _) = two_installations(temp.path());
        let [first, second] = registry.installations().to_vec().try_into().ok().unwrap();
        let mut settings = first.defaults();
        settings.preset = crate::adapters::Preset::Recommended;
        registry.set_settings(&first, settings.clone()).unwrap();
        assert_eq!(registry.settings(&first), Some(&settings));
        assert_eq!(registry.settings(&second), None);
    }

    #[test]
    fn a_moved_installation_keeps_its_identity_only_through_explicit_relocation() {
        let temp = tempfile::tempdir().unwrap();
        let adapter = descriptor("cnf-v117-amd");
        let old_root = temp.path().join("old");
        let new_root = temp.path().join("new");
        install(&old_root, &adapter);
        let state_path = temp.path().join("app/registry.json");
        let records_path = temp.path().join("app/installations.json");
        let descriptors = || {
            vec![Descriptor {
                adapter: adapter.clone(),
                trust: Trust::Official,
            }]
        };
        let load = |roots: &[PathBuf]| {
            let mut registry = Registry::discover(
                &descriptors(),
                roots,
                &temp.path().join("managed"),
                RegistryState::load(&state_path).unwrap(),
                crate::installations::Installations::load(&records_path).unwrap(),
                &[],
                state_path.clone(),
                None,
            );
            registry.persist().unwrap();
            registry
        };
        let mut registry = load(&[old_root.clone(), new_root.clone()]);
        let original = registry.installations()[0].clone();
        registry.select("cnf-v117-amd", &old_root).unwrap();
        registry.accept(&original, &"a".repeat(64), None).unwrap();

        // The user moves the folder. Discovery alone treats it as new.
        fs::rename(&old_root, &new_root).unwrap();
        let mut registry = load(&[old_root.clone(), new_root.clone()]);
        let moved = registry.installations()[0].clone();
        assert_ne!(moved.installation_id(), original.installation_id());
        let detached = registry.detached();
        assert_eq!(detached.len(), 1);
        assert_eq!(detached[0].installation_id, original.installation_id());
        assert!(registry.accepted(&moved).is_none());

        // Explicit relocation: identity and selection move. The executable
        // differs from the accepted digest, so acceptance does not.
        let relocation = registry
            .relocate(&original.installation_id(), &moved.installation_id())
            .unwrap();
        assert!(!relocation.acceptance_kept && !relocation.executable_identical);
        let registry = load(&[old_root.clone(), new_root.clone()]);
        assert!(registry.detached().is_empty());
        let active = registry.active();
        assert_eq!(active[0].root, new_root);
        assert_eq!(active[0].installation_id(), original.installation_id());
        assert!(registry.accepted(&active[0]).is_none());
        // Nothing was written into either runtime folder.
        let entries: Vec<_> = fs::read_dir(&new_root).unwrap().flatten().collect();
        assert_eq!(entries.len(), 1);
    }

    #[test]
    fn user_descriptors_skip_malformed_unsafe_and_reserved_environment() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("runtimes");
        std::fs::create_dir_all(&dir).unwrap();
        let valid = serde_json::json!({
            "version": 2, "id": "valid-user", "family": "Cnf", "name": "Valid",
            "revision": "1", "provenance": "test", "wrapper": "run.sh",
            "wrapperHash": "", "binary": "game.exe", "binaryHash": "",
            "cacheRoot": "cache", "cacheCompatibility": "x", "profile": "valid",
            "savePath": "saves",
            "modes": [{"id":"d","output":"1x1","internal":"1x1","upscaler":"n","quality":"Fixed","frameGeneration":"Off"}],
            "presets": {"Balanced": "d"}, "options": [], "marker": null,
            "rayTracing": null, "shaderSet": null, "recording": null,
            "benchmark": null, "shaderPreparation": null, "updateReview": null
        });
        std::fs::write(dir.join("valid.json"), serde_json::to_vec(&valid).unwrap()).unwrap();
        std::fs::write(dir.join("broken.json"), b"{ not json").unwrap();
        let mut unsafe_path = valid.clone();
        unsafe_path["id"] = "unsafe-path".into();
        unsafe_path["wrapper"] = "../escape.sh".into();
        std::fs::write(
            dir.join("unsafe.json"),
            serde_json::to_vec(&unsafe_path).unwrap(),
        )
        .unwrap();
        let mut dangerous_env = valid.clone();
        dangerous_env["id"] = "danger-env".into();
        dangerous_env["fixedEnv"] = serde_json::json!({"LD_PRELOAD": "/tmp/evil.so"});
        std::fs::write(
            dir.join("danger.json"),
            serde_json::to_vec(&dangerous_env).unwrap(),
        )
        .unwrap();

        let mut newer = valid.clone();
        newer["id"] = "newer-schema".into();
        newer["version"] = serde_json::json!(crate::adapters::MANIFEST_VERSION + 1);
        std::fs::write(dir.join("newer.json"), serde_json::to_vec(&newer).unwrap()).unwrap();
        let mut zero = valid.clone();
        zero["id"] = "zero-schema".into();
        zero["version"] = serde_json::json!(0);
        std::fs::write(dir.join("zero.json"), serde_json::to_vec(&zero).unwrap()).unwrap();

        let descriptors = user_descriptors(temp.path());
        assert_eq!(descriptors.len(), 1);
        assert_eq!(descriptors[0].adapter.id, "valid-user");
        assert_eq!(descriptors[0].trust, Trust::User);
    }

    #[test]
    fn newer_registry_schemas_are_rejected_without_being_rewritten() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("registry.json");
        std::fs::write(
            &path,
            format!(
                r#"{{"version":{},"active":{{}},"accepted":{{}}}}"#,
                REGISTRY_VERSION + 1
            ),
        )
        .unwrap();
        let before = std::fs::read(&path).unwrap();
        let error = RegistryState::load(&path).unwrap_err();
        assert!(error.contains("supports up to"), "{error}");
        assert_eq!(std::fs::read(&path).unwrap(), before);

        std::fs::write(&path, r#"{"version":3,"active":{},"future":true}"#).unwrap();
        let state = RegistryState::load(&path).unwrap();
        assert_eq!(state.version, 3);
        assert_eq!(state.extra["future"], serde_json::json!(true));
        // An unmigrated schema is refused, not reinterpreted.
        std::fs::write(&path, r#"{"version":2,"active":{},"accepted":{}}"#).unwrap();
        assert!(RegistryState::load(&path).is_err());
    }
}

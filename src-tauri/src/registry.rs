//! Runtime registry and the launcher's persistent state.
//!
//! A runtime descriptor (identity, launch recipe, pins) is separate from an
//! installation (where those files actually live). Several installations of
//! one runtime can coexist; exactly one is active for launching.
//!
//! Everything the launcher remembers about the user's choices and
//! installations lives in one document, `state.json`, which is replaced
//! atomically. A change such as importing a runtime is therefore one write:
//! it either happened completely or not at all.
//!
//! Trust is assigned by the launcher from where a descriptor came from. A
//! manifest cannot declare itself trusted.

use crate::adapters::Adapter;
use crate::contract::InstallationId;
use crate::installations::{InstallationRecord, Installations};
use crate::storage;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::ops::Deref;
use std::path::{Path, PathBuf};

/// The consolidated state document in the data directory.
pub const STATE: &str = "state.json";
/// Current `state.json` schema.
pub const STATE_VERSION: u32 = 1;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeSummary<'a> {
    #[serde(flatten)]
    pub view: crate::adapters::RuntimeView<'a>,
    pub trust: Trust,
    pub version: &'a str,
    pub root: String,
    /// Launcher-derived contract: installation identity, contract source,
    /// declared capabilities and protected paths.
    pub contract: crate::contract::RuntimeContract,
    /// How the user can remove it, when it is their own.
    pub removal: Option<crate::runtime_remove::Removal>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallationView {
    pub installation_id: InstallationId,
    pub runtime_id: String,
    pub version: String,
    pub root: String,
    pub source: crate::contract::ContractSource,
    pub active: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Trust {
    /// Shipped with the launcher.
    Official,
    /// Imported from a previous Pierhead setup.
    Legacy,
    /// Supplied by the user.
    User,
}

#[derive(Clone)]
pub struct Runtime {
    pub adapter: Adapter,
    pub root: PathBuf,
    pub trust: Trust,
    pub version: String,
    /// Persisted identifier of this installation, set by discovery.
    pub installation: Option<InstallationId>,
}

impl Deref for Runtime {
    type Target = Adapter;

    fn deref(&self) -> &Adapter {
        &self.adapter
    }
}

impl Runtime {
    pub fn new(adapter: Adapter, root: PathBuf, trust: Trust) -> Self {
        Self {
            version: adapter
                .release
                .clone()
                .unwrap_or_else(|| adapter.revision.clone()),
            adapter,
            root,
            trust,
            installation: None,
        }
    }

    pub fn path(&self, relative: &str) -> PathBuf {
        self.root.join(relative)
    }

    fn same_installation(&self, id: &str, root: &Path) -> bool {
        self.id == id && self.root == root
    }

    /// Stable identifier for this installation: the persisted one when
    /// discovery assigned it, otherwise the derivation it would be seeded with.
    pub fn installation_id(&self) -> InstallationId {
        self.installation
            .clone()
            .unwrap_or_else(|| InstallationId::derive(&self.id, &self.root))
    }

    pub fn contract_source(&self) -> crate::contract::ContractSource {
        crate::contract::ContractSource::of(self.trust)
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

/// An installation the user removed, whose files are still in a folder that is
/// searched for runtimes. Discovery passes over it until it is added again.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Removed {
    pub runtime_id: String,
    pub root: PathBuf,
}

/// `state.json`: preferences, the active installation of each runtime and
/// the installation records. Graphics settings are kept per installation in
/// the records only.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct State {
    pub version: u32,
    pub preferences: crate::Preferences,
    /// Active installation per runtime ID.
    pub active: BTreeMap<String, InstallationId>,
    pub installations: Installations,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<Removed>,
    /// Unknown top-level fields written by a newer launcher are preserved.
    #[serde(flatten)]
    pub extra: BTreeMap<String, serde_json::Value>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            version: STATE_VERSION,
            preferences: crate::Preferences::default(),
            active: BTreeMap::new(),
            installations: Installations::default(),
            removed: vec![],
            extra: BTreeMap::new(),
        }
    }
}

impl State {
    pub fn load(path: &Path) -> Result<Self, String> {
        match storage::json::<Self>(path) {
            Ok(state) if state.version > STATE_VERSION => Err(format!(
                "{} uses state schema {}; this launcher supports up to {STATE_VERSION}. Update Pierhead. The file was not changed.",
                path.display(),
                state.version
            )),
            Ok(state) => Ok(state),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(format!(
                "Cannot read {}: {error}. The file was not changed. Restore it from a migration backup or repair it before starting Pierhead.",
                path.display()
            )),
        }
    }

    /// Replaces the document atomically.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        let parent = path.parent().ok_or("State path has no parent directory")?;
        storage::private_dir(parent).map_err(|error| error.to_string())?;
        let mut document = self.clone();
        document.version = STATE_VERSION;
        // Settings are stored with the installation they belong to.
        document.preferences.settings.clear();
        storage::write_json(path, &document).map_err(|error| error.to_string())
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

/// The files in the configuration that describe a runtime ID. They need not be
/// named after it.
pub fn descriptor_files(config: &Path, id: &str) -> Vec<PathBuf> {
    [config.join("runtimes"), config.join("runtimes/legacy")]
        .iter()
        .filter_map(|dir| std::fs::read_dir(dir).ok())
        .flat_map(|entries| entries.flatten().take(100))
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "json")
                && storage::json::<serde_json::Value>(path).is_ok_and(|value| value["id"] == id)
        })
        .collect()
}

/// Finds installations of every descriptor.
///
/// Each descriptor is looked for in the configured runtime roots and in the
/// folders of its own installation records, so an imported folder stays
/// known without being added to the host configuration. `importing` names a
/// runtime and the folder it is being imported from.
///
/// Reviewed and legacy descriptors are found in every runtime root. A user
/// descriptor applies to a root that already has its record and to the
/// folder being imported. It is looked for in every root only while one of
/// its recorded installations is missing, so a moved copy can be found and
/// relocated, or when the runtime has no record at all. So importing one
/// runtime's folder never registers another runtime that has files there.
pub fn find(
    descriptors: &[Descriptor],
    runtime_roots: &[PathBuf],
    records: &Installations,
    importing: Option<(&str, &Path)>,
) -> Vec<Runtime> {
    let mut found: Vec<Runtime> = vec![];
    for descriptor in descriptors {
        let id = descriptor.adapter.id.as_str();
        let present = |root: &Path| {
            root.join(&descriptor.adapter.wrapper).is_file()
                || root.join(&descriptor.adapter.binary).is_file()
        };
        let own: Vec<&InstallationRecord> = records
            .records
            .values()
            .filter(|record| record.runtime_id == id)
            .collect();
        let search_everywhere = if own.is_empty() {
            importing.is_none_or(|(importing, _)| importing != id)
        } else {
            own.iter().any(|record| !present(&record.root))
        };
        let mut roots: Vec<(&Path, bool)> = runtime_roots
            .iter()
            .map(|root| {
                let applies = descriptor.trust != Trust::User
                    || search_everywhere
                    || records.find(id, root).is_some();
                (root.as_path(), applies)
            })
            .collect();
        roots.extend(own.iter().map(|record| (record.root.as_path(), true)));
        if let Some((importing, folder)) = importing
            && importing == id
        {
            roots.push((folder, true));
        }
        for (root, applies) in roots {
            if applies
                && present(root)
                && !found.iter().any(|item| item.same_installation(id, root))
            {
                found.push(Runtime::new(
                    descriptor.adapter.clone(),
                    root.to_path_buf(),
                    descriptor.trust,
                ));
            }
        }
    }
    found.sort_by(|a, b| a.id.cmp(&b.id).then_with(|| a.root.cmp(&b.root)));
    found
}

pub struct Registry {
    installations: Vec<Runtime>,
    /// Found, but the user removed them.
    hidden: Vec<Runtime>,
    state: State,
    path: PathBuf,
    /// Discovery added records or resolved legacy ownership.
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

/// A runtime the user removed that could be added again as it is.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemovedView {
    pub runtime_id: String,
    pub name: String,
    pub root: String,
}

/// Installation details for one that is no longer found where its record
/// says. Its data is kept; it can be relocated or remains detached.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DetachedView {
    pub installation_id: InstallationId,
    pub runtime_id: String,
    pub root: String,
    pub backups: usize,
    pub accepted: bool,
}

impl Registry {
    /// Gives every found installation a persisted record. `backups` are the
    /// save backups whose ownership may still need assigning.
    pub fn new(
        installations: Vec<Runtime>,
        mut state: State,
        backups: &[crate::installations::BackupSource],
        path: PathBuf,
    ) -> Self {
        let (hidden, mut installations): (Vec<_>, Vec<_>) =
            installations.into_iter().partition(|runtime| {
                state
                    .removed
                    .iter()
                    .any(|removed| runtime.same_installation(&removed.runtime_id, &removed.root))
            });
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
                root: &runtime.root,
                executable: digest.as_ref(),
            })
            .collect();
        let (ids, dirty) = state.installations.reconcile(&discovered, backups);
        drop(discovered);
        for (runtime, id) in installations.iter_mut().zip(ids) {
            runtime.installation = Some(id);
        }
        Self {
            installations,
            hidden,
            state,
            path,
            dirty,
        }
    }

    /// Writes the state if discovery added records or resolved legacy
    /// ownership.
    pub fn persist(&mut self) -> Result<(), String> {
        if self.dirty {
            self.state.save(&self.path)?;
            self.dirty = false;
        }
        Ok(())
    }

    /// Writes a changed copy of the state. Memory follows only a write that
    /// succeeded, so it always matches the file.
    fn commit(&mut self, state: State) -> Result<(), String> {
        state.save(&self.path)?;
        self.state = state;
        self.dirty = false;
        Ok(())
    }

    pub fn save_preferences(&mut self, preferences: &crate::Preferences) -> Result<(), String> {
        let mut state = self.state.clone();
        state.preferences = preferences.clone();
        self.commit(state)
    }

    pub fn record(&self, id: &InstallationId) -> Option<&InstallationRecord> {
        self.state.installations.records.get(id)
    }

    /// The installation a backup belongs to, by the same rule that assigns
    /// backups when the launcher starts. `None` for shared or legacy backups.
    /// `data` is the launcher data directory, which holds modded state.
    pub fn backup_owner(
        &self,
        backup: &crate::storage::Backup,
        data: &Path,
    ) -> Option<InstallationId> {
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
        self.state.installations.backup_owner(&source, &profiles)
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
                let record = self.record(id)?;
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
        self.state
            .installations
            .records
            .iter()
            .filter(|(id, _)| self.find(id).is_none())
            .map(|(id, record)| DetachedView {
                installation_id: id.clone(),
                runtime_id: record.runtime_id.clone(),
                root: record.root.display().to_string(),
                backups: record.backups.len(),
                accepted: record.accepted.is_some(),
            })
            .collect()
    }

    fn find(&self, id: &InstallationId) -> Option<&Runtime> {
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

    /// Runtimes that are there and that the user removed.
    pub fn hidden(&self) -> &[Runtime] {
        &self.hidden
    }

    pub fn removed_views(&self) -> Vec<RemovedView> {
        self.hidden
            .iter()
            .map(|runtime| RemovedView {
                runtime_id: runtime.id.clone(),
                name: runtime.name.clone(),
                root: runtime.root.display().to_string(),
            })
            .collect()
    }

    /// Whether any installation of a runtime is recorded, found or not.
    pub fn recorded(&self, runtime_id: &str) -> bool {
        self.state
            .installations
            .records
            .values()
            .any(|record| record.runtime_id == runtime_id)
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
                source: item.contract_source(),
                active: active
                    .iter()
                    .any(|selected| selected.id == item.id && selected.root == item.root),
            })
            .collect()
    }

    #[cfg(test)]
    pub fn state(&self) -> &State {
        &self.state
    }

    /// Executable acceptance of one installation. Never shared between
    /// installations of the same runtime.
    pub fn accepted(&self, runtime: &Runtime) -> Option<&Accepted> {
        self.record(&runtime.installation_id())?.accepted.as_ref()
    }

    /// Makes an installation active.
    pub fn select(&mut self, id: &str, root: &Path) -> Result<(), String> {
        let installation = self
            .installations
            .iter()
            .find(|item| item.id == id && item.root == root)
            .map(Runtime::installation_id)
            .ok_or("That runtime installation is not registered")?;
        if self.state.active.get(id) == Some(&installation) && !self.dirty {
            return Ok(());
        }
        let mut state = self.state.clone();
        state.active.insert(id.to_owned(), installation);
        self.commit(state)
    }

    fn update_record(
        &mut self,
        runtime: &Runtime,
        change: impl FnOnce(&mut InstallationRecord),
    ) -> Result<(), String> {
        let mut state = self.state.clone();
        let record = state
            .installations
            .records
            .get_mut(&runtime.installation_id())
            .ok_or("That runtime installation is not registered")?;
        change(record);
        self.commit(state)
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
        let accepted = Accepted {
            sha256: sha256.to_owned(),
            wrapper_sha256,
            at: storage::now(),
        };
        self.update_record(runtime, |record| record.accepted = Some(accepted))
    }

    /// Withdraws the executable acceptance of one installation.
    pub fn revoke(&mut self, runtime: &Runtime) -> Result<(), String> {
        if self.accepted(runtime).is_none() {
            return Ok(());
        }
        self.update_record(runtime, |record| record.accepted = None)
    }

    /// Settings saved for one installation, if any.
    pub fn settings(&self, runtime: &Runtime) -> Option<&crate::adapters::Settings> {
        self.record(&runtime.installation_id())?.settings.as_ref()
    }

    /// Gives a record without settings the runtime's current ones. Saved by
    /// the next write of the state.
    pub fn seed_settings(&mut self, runtime: &Runtime, settings: crate::adapters::Settings) {
        if let Some(record) = self
            .state
            .installations
            .records
            .get_mut(&runtime.installation_id())
            && record.settings.is_none()
        {
            record.settings = Some(settings);
            self.dirty = true;
        }
    }

    pub fn set_settings(
        &mut self,
        runtime: &Runtime,
        settings: crate::adapters::Settings,
    ) -> Result<(), String> {
        if self.settings(runtime) == Some(&settings) && !self.dirty {
            return Ok(());
        }
        self.update_record(runtime, |record| record.settings = Some(settings))
    }

    /// Moves a detached record's identity, settings, backups and history to
    /// the installation now discovered at another folder. See
    /// [`crate::installations::Installations::relocate`].
    pub fn relocate(
        &mut self,
        detached: &InstallationId,
        current: &InstallationId,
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
        let mut state = self.state.clone();
        let relocation = state.installations.relocate(
            detached,
            current,
            &attached,
            executable.as_deref(),
            Some(&reviewed),
        )?;
        // A selection that named the temporary record now names the original.
        if state.active.get(&runtime_id) == Some(current) {
            state.active.insert(runtime_id, detached.clone());
        }
        self.commit(state)?;
        for runtime in &mut self.installations {
            if runtime.installation.as_ref() == Some(current) {
                runtime.installation = Some(detached.clone());
            }
        }
        Ok(relocation)
    }

    /// Removes the record of an installation that was not found: its
    /// identity, settings, acceptance and selection. Its backups stay on
    /// disk without an owner. No file changes.
    pub fn forget_installation(&mut self, id: &InstallationId) -> Result<(), String> {
        if self.find(id).is_some() {
            return Err("Only a missing installation can be forgotten".into());
        }
        self.remove_installation(id, false)
    }

    /// Removes the record of an installation, found or not, as
    /// [`Registry::forget_installation`] describes. With `hide`, discovery
    /// passes over its folder from now on.
    pub fn remove_installation(&mut self, id: &InstallationId, hide: bool) -> Result<(), String> {
        let mut state = self.state.clone();
        let record = state
            .installations
            .records
            .remove(id)
            .ok_or("That installation is not recorded")?;
        state
            .installations
            .unassigned
            .backups
            .extend(record.backups);
        state.active.retain(|_, active| active != id);
        if hide {
            state.removed.push(Removed {
                runtime_id: record.runtime_id,
                root: record.root,
            });
        }
        self.commit(state)
    }

    /// Removes the selection and executable acceptance of a runtime's
    /// installations. Runtime files are never touched and records are kept.
    pub fn forget(&mut self, id: &str) -> Result<(), String> {
        let mut state = self.state.clone();
        state.active.remove(id);
        for record in state.installations.records.values_mut() {
            if record.runtime_id == id {
                record.accepted = None;
            }
        }
        state.installations.unassigned.accepted.remove(id);
        self.commit(state)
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

    /// Discovery without backups.
    fn discover(
        descriptors: &[Descriptor],
        roots: &[PathBuf],
        state: State,
        state_path: PathBuf,
    ) -> Registry {
        let found = find(descriptors, roots, &state.installations, None);
        Registry::new(found, state, &[], state_path)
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
        let state_path = temp.path().join("app/state.json");
        let registry = discover(
            &[Descriptor {
                adapter,
                trust: Trust::Official,
            }],
            &[first.clone(), second.clone()],
            State::default(),
            state_path.clone(),
        );
        assert_eq!(registry.installations.len(), 2);
        assert_eq!(registry.active().len(), 1);
        assert_eq!(registry.active()[0].root, first);
        assert_eq!(registry.active()[0].trust, Trust::Official);

        let mut registry = registry;
        registry.select("cnf-v117-amd", &second).unwrap();
        let reloaded = discover(
            &[],
            &[first.clone(), second.clone()],
            State::load(&state_path).unwrap(),
            state_path,
        );
        // No descriptors means no installations; the saved state stays valid.
        assert!(reloaded.active().is_empty());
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
                State::default(),
                temp.path().join("state.json"),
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
            State::default(),
            temp.join("app/state.json"),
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
        let saved = State::load(&temp.path().join("app/state.json")).unwrap();
        assert!(
            saved.installations.records[&first.installation_id()]
                .accepted
                .is_some()
        );
        registry.revoke(&first).unwrap();
        assert!(registry.accepted(&first).is_none());
        registry.accept(&first, &"a".repeat(64), None).unwrap();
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
    fn a_selection_is_one_write_of_the_state_document() {
        let temp = tempfile::tempdir().unwrap();
        let (mut registry, first, second) = two_installations(temp.path());
        registry.select("cnf-v117-amd", &first).unwrap();
        registry.select("cnf-v117-amd", &second).unwrap();
        assert_eq!(registry.active()[0].root, second);
        let saved = State::load(&temp.path().join("app/state.json")).unwrap();
        assert_eq!(saved.version, STATE_VERSION);
        assert_eq!(
            saved.active["cnf-v117-amd"],
            registry.active()[0].installation_id()
        );
        assert_eq!(saved.installations.records.len(), 2);
    }

    #[test]
    fn an_imported_folder_is_found_through_its_record_without_a_runtime_root() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("elsewhere/runtime");
        let adapter = descriptor("cnf-v117-amd");
        install(&folder, &adapter);
        let path = temp.path().join("app/state.json");
        let descriptors = || {
            vec![Descriptor {
                adapter: adapter.clone(),
                trust: Trust::Official,
            }]
        };
        let state = State::load(&path).unwrap();
        let found = find(
            &descriptors(),
            &[],
            &state.installations,
            Some(("cnf-v117-amd", &folder)),
        );
        let mut registry = Registry::new(found, state, &[], path.clone());
        registry.select("cnf-v117-amd", &folder).unwrap();
        // Later starts find it through the record alone.
        let state = State::load(&path).unwrap();
        let found = find(&descriptors(), &[], &state.installations, None);
        let registry = Registry::new(found, state, &[], path);
        assert_eq!(registry.active()[0].root, folder);
        assert!(registry.detached().is_empty());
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
        let state_path = temp.path().join("app/state.json");
        let descriptors = || {
            vec![Descriptor {
                adapter: adapter.clone(),
                trust: Trust::Official,
            }]
        };
        let load = |roots: &[PathBuf]| {
            let state = State::load(&state_path).unwrap();
            let found = find(&descriptors(), roots, &state.installations, None);
            let mut registry = Registry::new(found, state, &[], state_path.clone());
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
    fn newer_or_malformed_state_is_rejected_without_being_rewritten() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("state.json");
        std::fs::write(&path, format!(r#"{{"version":{}}}"#, STATE_VERSION + 1)).unwrap();
        let before = std::fs::read(&path).unwrap();
        let error = State::load(&path).unwrap_err();
        assert!(error.contains("supports up to"), "{error}");
        assert_eq!(std::fs::read(&path).unwrap(), before);
        std::fs::write(&path, b"{ nope").unwrap();
        assert!(State::load(&path).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"{ nope");

        // Unknown fields survive a save; settings live in the records only.
        std::fs::write(&path, r#"{"version":1,"future":true}"#).unwrap();
        let mut state = State::load(&path).unwrap();
        state
            .preferences
            .settings
            .insert("cnf-v117-amd".into(), descriptor("cnf-v117-amd").defaults());
        state.save(&path).unwrap();
        let saved: serde_json::Value = storage::json(&path).unwrap();
        assert_eq!(saved["future"], serde_json::json!(true));
        assert!(saved["preferences"].get("settings").is_none());
    }
}

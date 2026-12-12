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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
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

    /// Stable identifier for this installation; see [`crate::contract::InstallationId`].
    pub fn installation_id(&self) -> crate::contract::InstallationId {
        crate::contract::InstallationId::derive(&self.id, self.origin, &self.root)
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

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RegistryState {
    #[serde(default = "legacy_registry_version")]
    pub version: u32,
    /// Active installation root per runtime ID.
    pub active: BTreeMap<String, PathBuf>,
    /// Remembered executable digest acceptance per runtime ID.
    pub accepted: BTreeMap<String, Accepted>,
    /// Unknown top-level fields written by a newer launcher are preserved.
    #[serde(flatten)]
    pub extra: BTreeMap<String, serde_json::Value>,
}

/// Current registry schema.
pub const REGISTRY_VERSION: u32 = 2;

fn legacy_registry_version() -> u32 {
    1
}

impl Default for RegistryState {
    fn default() -> Self {
        Self {
            version: REGISTRY_VERSION,
            active: BTreeMap::new(),
            accepted: BTreeMap::new(),
            extra: BTreeMap::new(),
        }
    }
}

impl RegistryState {
    pub fn load(path: &Path) -> Result<Self, String> {
        match storage::json::<Self>(path) {
            Ok(state) => {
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
    state_path: PathBuf,
}

impl Registry {
    /// Discovers installations of every descriptor in every runtime root, plus
    /// managed installations below the launcher data directory.
    pub fn discover(
        descriptors: &[Descriptor],
        runtime_roots: &[PathBuf],
        managed_root: &Path,
        state: RegistryState,
        state_path: PathBuf,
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
            for root in runtime_roots {
                let installed = root.join(&descriptor.adapter.wrapper).is_file()
                    || root.join(&descriptor.adapter.binary).is_file();
                if installed {
                    push(Runtime {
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
        Self {
            installations,
            state,
            state_path,
        }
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
                .and_then(|root| {
                    self.installations
                        .iter()
                        .find(|item| item.id == runtime.id && &item.root == root)
                })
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

    pub fn accepted(&self, id: &str) -> Option<&Accepted> {
        self.state.accepted.get(id)
    }

    pub fn save(&self) -> Result<(), String> {
        let parent = self
            .state_path
            .parent()
            .ok_or("Registry path has no parent directory")?;
        storage::private_dir(parent).map_err(|error| error.to_string())?;
        storage::write_json(&self.state_path, &self.state).map_err(|error| error.to_string())
    }

    pub fn select(&mut self, id: &str, root: &Path) -> Result<(), String> {
        if !self
            .installations
            .iter()
            .any(|item| item.id == id && item.root == root)
        {
            return Err("That runtime installation is not registered".into());
        }
        self.state.active.insert(id.to_owned(), root.to_path_buf());
        self.save()
    }

    pub fn accept(
        &mut self,
        id: &str,
        sha256: &str,
        wrapper_sha256: Option<String>,
    ) -> Result<(), String> {
        if sha256.is_empty() {
            return Err("Cannot accept an empty executable digest".into());
        }
        self.state.accepted.insert(
            id.to_owned(),
            Accepted {
                sha256: sha256.to_owned(),
                wrapper_sha256,
                at: storage::now(),
            },
        );
        self.save()
    }

    /// Removes the registry selection only. Runtime files are never touched,
    /// whether the installation is external or managed.
    pub fn forget(&mut self, id: &str) -> Result<(), String> {
        self.state.active.remove(id);
        self.state.accepted.remove(id);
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
        let registry = Registry::discover(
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
        let reloaded = Registry::discover(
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
        let mut registry =
            Registry::discover(&[], &[], &managed, RegistryState::default(), state_path);
        assert_eq!(registry.installations.len(), 2);
        assert_eq!(registry.active().len(), 1);
        assert_eq!(registry.active()[0].origin, Origin::Managed);
        assert_eq!(registry.active()[0].version, "1.0.0");
        let second = registry.installations[1].root.clone();
        registry.select(&adapter.id, &second).unwrap();
        assert_eq!(registry.active()[0].version, "2.0.0");
        registry.forget(&adapter.id).unwrap();
        assert!(second.join("runtime.bin").is_file());
        assert!(registry.accepted(&adapter.id).is_none());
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
        let registry = Registry::discover(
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
            Registry::discover(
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
    fn previous_release_registry_loads_unchanged_with_derived_identity() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("registry.json");
        let fixture = include_str!("../fixtures/v0.5.0-alpha.1/registry.json");
        fs::write(&path, fixture).unwrap();
        let state = RegistryState::load(&path).unwrap();
        // C01 adds no persisted fields: the document is read as before and
        // nothing is written on load.
        assert_eq!(fs::read_to_string(&path).unwrap(), fixture);
        for (id, root) in &state.active {
            let derived = crate::contract::InstallationId::derive(id, Origin::External, root);
            assert_eq!(derived.runtime_id(), id);
        }
    }

    #[test]
    fn acceptance_is_remembered_per_runtime_and_resettable() {
        let temp = tempfile::tempdir().unwrap();
        let state_path = temp.path().join("registry.json");
        let mut registry = Registry::discover(
            &[],
            &[],
            &temp.path().join("m"),
            RegistryState::default(),
            state_path,
        );
        registry
            .accept("cnf-v117-amd", &"a".repeat(64), None)
            .unwrap();
        assert_eq!(
            registry
                .accepted("cnf-v117-amd")
                .map(|item| item.sha256.as_str()),
            Some("a".repeat(64).as_str())
        );
        registry.forget("cnf-v117-amd").unwrap();
        assert!(registry.accepted("cnf-v117-amd").is_none());
    }

    #[test]
    fn wrapper_acceptance_is_digest_bound_and_optional() {
        let temp = tempfile::tempdir().unwrap();
        let state_path = temp.path().join("registry.json");
        let mut registry = Registry::discover(
            &[],
            &[],
            &temp.path().join("m"),
            RegistryState::default(),
            state_path,
        );
        let wrapper = "b".repeat(64);
        registry
            .accept("custom-runtime", &"a".repeat(64), Some(wrapper.clone()))
            .unwrap();
        let accepted = registry.accepted("custom-runtime").unwrap();
        assert_eq!(accepted.wrapper_sha256.as_deref(), Some(wrapper.as_str()));
        // A changed wrapper digest no longer matches the remembered one.
        assert_ne!(
            accepted.wrapper_sha256.as_deref(),
            Some("c".repeat(64).as_str())
        );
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

        std::fs::write(
            &path,
            r#"{"version":1,"active":{},"accepted":{},"future":true}"#,
        )
        .unwrap();
        let state = RegistryState::load(&path).unwrap();
        assert_eq!(state.version, 1);
        assert_eq!(state.extra["future"], serde_json::json!(true));
    }
}

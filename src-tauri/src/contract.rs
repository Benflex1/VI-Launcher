//! Declarative runtime contract (ROADMAP C01).
//!
//! A runtime descriptor ([`Adapter`]) says *what* a runtime is. This module
//! derives the launcher-owned facts that other subsystems — the runtime
//! lifecycle (C02–C05) and mod management (M01–M07) — are allowed to rely on:
//!
//! - [`InstallationId`]: a stable identifier for one installation of one
//!   runtime, so per-installation state is never keyed by runtime ID alone.
//! - [`ContractSource`]: where the contract came from. Reviewed compatibility
//!   metadata (bundled with the launcher) is kept apart from user imports and
//!   from managed installations, and a manifest can never choose its source.
//! - [`RuntimeCapabilities`]: what the descriptor declares, independent of the
//!   current host or of whether the files are present.
//! - [`PathPolicy`]: which runtime-relative paths are integrity-protected and
//!   which are runtime-owned state, so no later feature writes into a reviewed
//!   file by accident.
//! - [`LifecyclePolicy`] and [`ManagedInstall`]: the server-side gate that
//!   keeps managed installation and native launch disabled until an
//!   authorized upstream contract is verified end to end.
//!
//! Everything here is derived from data the launcher already has. Nothing is
//! persisted, so this module needs no data migration and older registries,
//! preferences and descriptors keep working unchanged.

use crate::adapters::{Adapter, safe_relative};
use crate::registry::{Origin, Trust};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

/// Version of the derived contract the frontend and other subsystems read.
/// Bump it when a field changes meaning; adding a field does not need a bump.
pub const RUNTIME_CONTRACT_VERSION: u32 = 1;

/// Domain separator for installation identifiers. Changing it changes every
/// identifier, so it is versioned rather than edited.
const INSTALLATION_ID_DOMAIN: &[u8] = b"vi-launcher/installation-id/v1\0";
const INSTALLATION_ID_HEX: usize = 16;

/// Stable identifier for one installation of one runtime.
///
/// Format: `<runtime-id>.<16 lowercase hex>`. The runtime ID cannot contain a
/// dot, so the separator is unambiguous and the runtime ID can always be
/// recovered. The suffix is derived from the origin and the root path as the
/// registry stores it, so the same installation gets the same identifier on
/// every start without any persisted state. Moving an installation to another
/// root yields a new identifier; C03 is expected to add an explicit,
/// persisted re-association for that case.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct InstallationId(String);

impl InstallationId {
    pub fn derive(runtime_id: &str, origin: Origin, root: &Path) -> Self {
        let mut sha = Sha256::new();
        sha.update(INSTALLATION_ID_DOMAIN);
        sha.update(runtime_id.as_bytes());
        sha.update([0]);
        sha.update(match origin {
            Origin::External => b"external".as_slice(),
            Origin::Managed => b"managed".as_slice(),
        });
        sha.update([0]);
        sha.update(root.as_os_str().as_bytes());
        let digest = format!("{:x}", sha.finalize());
        Self(format!("{runtime_id}.{}", &digest[..INSTALLATION_ID_HEX]))
    }

    /// Validates an identifier received from the webview or a document.
    pub fn parse(value: &str) -> Result<Self, String> {
        let (runtime, suffix) = value
            .rsplit_once('.')
            .ok_or("Invalid installation identifier")?;
        if !crate::storage::id(runtime)
            || suffix.len() != INSTALLATION_ID_HEX
            || !suffix
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return Err("Invalid installation identifier".into());
        }
        Ok(Self(value.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn runtime_id(&self) -> &str {
        self.0
            .rsplit_once('.')
            .map_or(self.0.as_str(), |(runtime, _)| runtime)
    }
}

impl TryFrom<String> for InstallationId {
    type Error = String;

    fn try_from(value: String) -> Result<Self, String> {
        Self::parse(&value)
    }
}

impl From<InstallationId> for String {
    fn from(id: InstallationId) -> Self {
        id.0
    }
}

impl std::fmt::Display for InstallationId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Where a runtime contract came from. Assigned by the launcher, never read
/// from a manifest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ContractSource {
    /// Bundled, independently reviewed compatibility metadata.
    Reviewed,
    /// A descriptor carried over from a previous VI Launcher setup.
    Imported,
    /// A descriptor the user supplied for an installation they own.
    UserSupplied,
    /// A descriptor found inside a launcher-managed installation. Managed
    /// installations are unreviewed until C02 proves an authorized contract.
    Managed,
}

impl ContractSource {
    pub fn of(trust: Trust, origin: Origin) -> Self {
        match (trust, origin) {
            (_, Origin::Managed) => Self::Managed,
            (Trust::Official, Origin::External) => Self::Reviewed,
            (Trust::Legacy, Origin::External) => Self::Imported,
            (Trust::User, Origin::External) => Self::UserSupplied,
        }
    }

    /// Only bundled reviewed metadata may be used to qualify a build for
    /// managed installation or native launch.
    pub fn reviewed(self) -> bool {
        self == Self::Reviewed
    }
}

/// Launch kinds the descriptor declares. Availability on this host, file
/// presence and integrity are reported separately by the runtime view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchCapabilities {
    pub play: bool,
    pub diagnostic_timing: bool,
    pub record: bool,
    pub capture: bool,
    pub benchmark: bool,
    pub shader_preparation: bool,
}

/// How the runtime keeps saves and settings apart from other installations.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveIsolation {
    /// Save profile name. Backups and restores are keyed by it.
    pub profile: String,
    /// Runtime-relative save directory.
    pub save_path: String,
    /// The descriptor knowingly shares another build's saves; launch is
    /// refused until it has an isolated profile.
    pub shared_risk: bool,
}

pub use crate::mod_contract::ModSupport;

/// Capabilities declared by a descriptor.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeCapabilities {
    pub launch: LaunchCapabilities,
    /// Standalone telemetry output is declared.
    pub telemetry: bool,
    pub saves: SaveIsolation,
    /// A native upstream install/launch contract is declared. This alone
    /// never enables managed installation; see [`ManagedInstall`].
    pub native_install: bool,
    pub mods: ModSupport,
}

impl RuntimeCapabilities {
    pub fn of(adapter: &Adapter) -> Self {
        let reviewed_task = |task: &Option<crate::adapters::TaskSpec>| {
            task.as_ref()
                .is_some_and(|task| !task.review.trim().is_empty())
        };
        Self {
            launch: LaunchCapabilities {
                play: true,
                diagnostic_timing: adapter.detailed_timing,
                record: adapter.recording.is_some(),
                capture: adapter.capture && adapter.capture_driver.is_some(),
                benchmark: reviewed_task(&adapter.benchmark),
                shader_preparation: reviewed_task(&adapter.shader_preparation),
            },
            telemetry: adapter.telemetry_root.is_some(),
            saves: SaveIsolation {
                profile: adapter.profile.clone(),
                save_path: adapter.save_path.clone(),
                shared_risk: adapter.shared_save_risk,
            },
            native_install: adapter.native_install.is_some(),
            mods: ModSupport::Undeclared,
        }
    }
}

/// How a runtime-relative path is treated by the launcher.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PathClass {
    /// A reviewed file or tree whose bytes are verified before use, or a
    /// directory that contains one. The launcher and any future feature must
    /// never write, replace, rename or delete it.
    Protected,
    /// Runtime-owned mutable state (saves, caches, telemetry, captures). Only
    /// the runtime and the launcher's own backup/restore code write here.
    State,
    /// Not claimed by the contract. Deny by default: a later feature must
    /// declare an explicit allowlist before writing to such a path.
    Unclaimed,
}

/// Integrity and state paths declared by a descriptor, all relative to the
/// installation root.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PathPolicy {
    pub protected: Vec<String>,
    pub state: Vec<String>,
    /// `[state, protected]` pairs that overlap. Reviewed descriptors have
    /// none (tested); a user descriptor that does is reported, not rejected,
    /// so existing imports keep loading.
    pub conflicts: Vec<[String; 2]>,
}

impl PathPolicy {
    pub fn of(adapter: &Adapter) -> Self {
        let mut protected = vec![adapter.wrapper.clone(), adapter.binary.clone()];
        if let Some(recording) = &adapter.recording {
            protected.push(recording.wrapper.clone());
            protected.extend(recording.binary.clone());
            protected.extend(recording.required_files.keys().cloned());
        }
        for task in [&adapter.benchmark, &adapter.shader_preparation]
            .into_iter()
            .flatten()
        {
            protected.push(task.wrapper.clone());
        }
        protected.extend(adapter.shader_set.iter().map(|set| set.path.clone()));
        protected.extend(adapter.capture_driver.clone());
        let mut state = vec![adapter.save_path.clone(), adapter.cache_root.clone()];
        state.extend(adapter.telemetry_root.clone());
        state.extend(adapter.capture_output.clone());
        if let Some(native) = &adapter.native_install {
            protected.push(native.entry_point.clone());
            protected.extend(native.required_files.iter().cloned());
            state.extend(native.persistent_dirs.iter().cloned());
        }
        let tidy = |paths: &mut Vec<String>| {
            paths.retain(|path| !path.is_empty());
            paths.sort();
            paths.dedup();
        };
        tidy(&mut protected);
        tidy(&mut state);
        let conflicts = overlaps(&state, &protected);
        Self {
            protected,
            state,
            conflicts,
        }
    }

    /// Classifies a runtime-relative path. Unsafe paths (absolute, `..`,
    /// empty) are an error rather than a class.
    pub fn classify(&self, relative: &str) -> Result<PathClass, String> {
        if !safe_relative(relative) {
            return Err(format!("Unsafe runtime-relative path: {relative}"));
        }
        let path = Path::new(relative);
        // A path is protected when it is a protected entry, lies below one,
        // or is a directory containing one (replacing it would replace the
        // reviewed file too).
        if self.protected.iter().any(|entry| {
            let entry = Path::new(entry);
            path.starts_with(entry) || entry.starts_with(path)
        }) {
            return Ok(PathClass::Protected);
        }
        if self
            .state
            .iter()
            .any(|entry| path.starts_with(Path::new(entry)))
        {
            return Ok(PathClass::State);
        }
        Ok(PathClass::Unclaimed)
    }
}

/// State entries that overlap a protected entry. A sound contract has none:
/// saving or restoring state must never touch a reviewed file.
fn overlaps(state: &[String], protected: &[String]) -> Vec<[String; 2]> {
    let mut conflicts = vec![];
    for s in state {
        for p in protected {
            let (state_path, protected_path) = (Path::new(s), Path::new(p));
            if state_path.starts_with(protected_path) || protected_path.starts_with(state_path) {
                conflicts.push([s.clone(), p.clone()]);
            }
        }
    }
    conflicts
}

/// Launcher-wide lifecycle switches. Compiled in, not user-configurable, so
/// no preference, descriptor or webview request can turn them on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LifecyclePolicy {
    pub managed_install: bool,
}

impl LifecyclePolicy {
    /// Managed installation and native launch stay disabled until at least
    /// one authorized upstream contract is proven end to end (C02 gate).
    pub const CURRENT: Self = Self {
        managed_install: false,
    };
}

/// Whether a runtime may be installed into, and launched from, the managed
/// store.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagedInstall {
    pub eligible: bool,
    /// Plain-language reason when not eligible.
    pub reason: Option<&'static str>,
}

pub const MANAGED_INSTALL_DISABLED: &str = "Managed installation is not available yet. It stays disabled until an authorized upstream install contract has been verified end to end; import an existing installation instead.";
pub const MANAGED_INSTALL_UNREVIEWED: &str = "Only runtimes with reviewed compatibility metadata can be installed or launched from the managed store.";
pub const MANAGED_INSTALL_NO_CONTRACT: &str =
    "This runtime has no reviewed native install contract, so it is import-only.";
pub const MANAGED_INSTALL_UNAUTHORIZED: &str = "This runtime's install contract has no reviewed permission from its upstream project to download and install its releases, so it is import-only.";
pub const MANAGED_INSTALL_UNPINNED: &str = "This runtime's install contract has no reviewed archive and executable digests, so it is import-only. A checksum published next to a download is not independent evidence of who published it.";

impl ManagedInstall {
    /// The global switch is only the first gate. Each runtime is then judged
    /// on its own reviewed contract: reviewed metadata, a native install
    /// contract, a reviewed upstream authorization for the descriptor's own
    /// repository, at least one reviewed archive pin and the executable pin.
    pub fn decide(policy: LifecyclePolicy, source: ContractSource, adapter: &Adapter) -> Self {
        let sha256 =
            |digest: &str| digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit());
        let reason = if !policy.managed_install {
            Some(MANAGED_INSTALL_DISABLED)
        } else if !source.reviewed() {
            Some(MANAGED_INSTALL_UNREVIEWED)
        } else if let Some(contract) = &adapter.native_install {
            let repository = adapter
                .upstream
                .as_deref()
                .and_then(crate::lifecycle::github_repo);
            let authorized = contract
                .authorization
                .as_ref()
                .is_some_and(|authorization| {
                    repository.as_deref() == Some(authorization.repository.as_str())
                        && !authorization.license.trim().is_empty()
                        && !authorization.review.trim().is_empty()
                });
            let pinned = !contract.archives.is_empty()
                && contract.archives.values().all(|digest| sha256(digest))
                && sha256(&adapter.binary_hash);
            if !authorized {
                Some(MANAGED_INSTALL_UNAUTHORIZED)
            } else if !pinned {
                Some(MANAGED_INSTALL_UNPINNED)
            } else {
                None
            }
        } else {
            Some(MANAGED_INSTALL_NO_CONTRACT)
        };
        Self {
            eligible: reason.is_none(),
            reason,
        }
    }

    pub fn require(&self) -> Result<(), String> {
        match self.reason {
            Some(reason) => Err(reason.to_owned()),
            None => Ok(()),
        }
    }
}

/// The derived contract for one installation, sent to the frontend and used
/// by lifecycle and (later) mod management code.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeContract {
    pub version: u32,
    pub installation_id: InstallationId,
    pub source: ContractSource,
    pub capabilities: RuntimeCapabilities,
    pub paths: PathPolicy,
    pub managed_install: ManagedInstall,
}

impl RuntimeContract {
    pub fn of(runtime: &crate::registry::Runtime, policy: LifecyclePolicy) -> Self {
        let source = ContractSource::of(runtime.trust, runtime.origin);
        Self {
            version: RUNTIME_CONTRACT_VERSION,
            // The persisted identity, which survives an explicit relocation.
            installation_id: runtime.installation_id(),
            source,
            capabilities: RuntimeCapabilities {
                mods: ModSupport::derive(
                    source,
                    runtime,
                    crate::mod_contract::ModPolicy::current(),
                    &crate::mod_contract::registered_contracts(),
                ),
                ..RuntimeCapabilities::of(runtime)
            },
            paths: PathPolicy::of(runtime),
            managed_install: ManagedInstall::decide(policy, source, runtime),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::roster;
    use std::path::PathBuf;

    fn adapter(id: &str) -> Adapter {
        roster(false).into_iter().find(|a| a.id == id).unwrap()
    }

    #[test]
    fn installation_ids_are_stable_distinct_and_parseable() {
        let root = Path::new("/srv/Games");
        let first = InstallationId::derive("cnf-v117-amd", Origin::External, root);
        assert_eq!(
            first,
            InstallationId::derive("cnf-v117-amd", Origin::External, root)
        );
        assert_eq!(first.runtime_id(), "cnf-v117-amd");
        assert_eq!(InstallationId::parse(first.as_str()).unwrap(), first);
        // Golden value: the derivation is part of the persisted contract once
        // later milestones key state by it, so it must never drift silently.
        assert_eq!(first.as_str(), "cnf-v117-amd.037de6c51b5e8012");
        for other in [
            InstallationId::derive("cnf-v117-amd", Origin::External, Path::new("/srv/Other")),
            InstallationId::derive("cnf-v117-amd", Origin::Managed, root),
            InstallationId::derive("cnf-v118-stream", Origin::External, root),
        ] {
            assert_ne!(other, first);
        }
    }

    #[test]
    fn malformed_installation_ids_are_rejected() {
        for bad in [
            "",
            "cnf-v117-amd",
            "cnf-v117-amd.",
            "cnf-v117-amd.A0B5A1FE48DD4A85",
            "cnf-v117-amd.a0b5a1fe48dd4a8",
            "cnf-v117-amd.037de6c51b5e80120",
            "cnf-v117-amd.zzzzzzzzzzzzzzzz",
            "../x.037de6c51b5e8012",
            ".037de6c51b5e8012",
            "a/b.037de6c51b5e8012",
        ] {
            assert!(InstallationId::parse(bad).is_err(), "{bad}");
            assert!(
                serde_json::from_value::<InstallationId>(serde_json::json!(bad)).is_err(),
                "{bad}"
            );
        }
        let id: InstallationId =
            serde_json::from_value(serde_json::json!("x.0123456789abcdef")).unwrap();
        assert_eq!(serde_json::to_value(&id).unwrap(), "x.0123456789abcdef");
    }

    #[test]
    fn contract_source_is_assigned_from_trust_and_origin_only() {
        assert_eq!(
            ContractSource::of(Trust::Official, Origin::External),
            ContractSource::Reviewed
        );
        assert_eq!(
            ContractSource::of(Trust::Legacy, Origin::External),
            ContractSource::Imported
        );
        assert_eq!(
            ContractSource::of(Trust::User, Origin::External),
            ContractSource::UserSupplied
        );
        for trust in [Trust::Official, Trust::Legacy, Trust::User] {
            assert_eq!(
                ContractSource::of(trust, Origin::Managed),
                ContractSource::Managed
            );
            assert!(!ContractSource::of(trust, Origin::Managed).reviewed());
        }
    }

    #[test]
    fn capabilities_reflect_declarations_not_host_state() {
        let v117 = RuntimeCapabilities::of(&adapter("cnf-v117-amd"));
        assert!(v117.launch.play && v117.launch.record);
        assert!(!v117.launch.capture && !v117.launch.shader_preparation);
        assert!(!v117.telemetry);
        assert_eq!(v117.saves.profile, "cnf");
        assert!(!v117.native_install);
        assert_eq!(v117.mods, ModSupport::Undeclared);
        let stream = RuntimeCapabilities::of(&adapter("cnf-v118-stream"));
        assert!(stream.telemetry);
        let json = serde_json::to_value(&v117).unwrap();
        assert_eq!(json["mods"]["state"], "undeclared");
        assert_eq!(json["launch"]["record"], true);
    }

    #[test]
    fn protected_paths_cover_every_verified_file_and_never_overlap_state() {
        for adapter in roster(false) {
            let policy = PathPolicy::of(&adapter);
            assert!(policy.conflicts.is_empty(), "{}", adapter.id);
            assert_eq!(
                policy.classify(&adapter.wrapper).unwrap(),
                PathClass::Protected
            );
            assert_eq!(
                policy.classify(&adapter.binary).unwrap(),
                PathClass::Protected
            );
            if let Some(recording) = &adapter.recording {
                assert_eq!(
                    policy.classify(&recording.wrapper).unwrap(),
                    PathClass::Protected
                );
                for file in recording.required_files.keys() {
                    assert_eq!(policy.classify(file).unwrap(), PathClass::Protected);
                }
            }
            if let Some(set) = &adapter.shader_set {
                let inside = format!("{}/any/file.dxil", set.path);
                assert_eq!(policy.classify(&inside).unwrap(), PathClass::Protected);
            }
            let save = format!("{}/slot/save.dat", adapter.save_path);
            assert_eq!(policy.classify(&save).unwrap(), PathClass::State);
            assert_eq!(
                policy.classify(&adapter.cache_root).unwrap(),
                PathClass::State
            );
        }
    }

    #[test]
    fn classification_rejects_unsafe_paths_and_protects_ancestors() {
        let adapter = adapter("cnf-v117-amd");
        let policy = PathPolicy::of(&adapter);
        for bad in ["", "/etc/passwd", "../x", "a/../../x"] {
            assert!(policy.classify(bad).is_err(), "{bad}");
        }
        // Replacing a directory that contains the reviewed executable would
        // replace the executable too.
        let parent = Path::new(&adapter.binary)
            .parent()
            .unwrap()
            .to_str()
            .unwrap();
        assert_eq!(policy.classify(parent).unwrap(), PathClass::Protected);
        assert_eq!(policy.classify("cnf-eval").unwrap(), PathClass::Protected);
        // A sibling beside the executable is not protected, but is not
        // writable either: it is unclaimed and needs an explicit allowlist.
        let sibling = format!("{parent}/extra.dll");
        assert_eq!(policy.classify(&sibling).unwrap(), PathClass::Unclaimed);
        assert_eq!(
            policy.classify("unrelated/file").unwrap(),
            PathClass::Unclaimed
        );
    }

    #[test]
    fn overlapping_state_and_protected_paths_are_reported() {
        let mut adapter = adapter("cnf-v117-amd");
        adapter.save_path = Path::new(&adapter.binary)
            .parent()
            .unwrap()
            .display()
            .to_string();
        let conflicts = PathPolicy::of(&adapter).conflicts;
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0][1], adapter.binary);
    }

    #[test]
    fn native_install_paths_are_classified() {
        let mut adapter = adapter("cnf-v117-amd");
        adapter.native_install = Some(crate::native::InstallContract {
            entry_point: "bin/run".into(),
            required_files: vec!["bin/game.exe".into()],
            persistent_dirs: vec!["persist".into()],
            ..Default::default()
        });
        let policy = PathPolicy::of(&adapter);
        assert_eq!(policy.classify("bin/run").unwrap(), PathClass::Protected);
        assert_eq!(
            policy.classify("bin/game.exe").unwrap(),
            PathClass::Protected
        );
        assert_eq!(policy.classify("persist/cfg").unwrap(), PathClass::State);
    }

    #[test]
    fn managed_install_is_disabled_by_the_current_policy_for_every_runtime() {
        const { assert!(!LifecyclePolicy::CURRENT.managed_install) };
        for mut adapter in roster(false) {
            // Even a reviewed descriptor with a native contract stays disabled.
            adapter.native_install = Some(crate::native::InstallContract {
                entry_point: "run".into(),
                ..Default::default()
            });
            for source in [
                ContractSource::Reviewed,
                ContractSource::Imported,
                ContractSource::UserSupplied,
                ContractSource::Managed,
            ] {
                let decision = ManagedInstall::decide(LifecyclePolicy::CURRENT, source, &adapter);
                assert!(!decision.eligible);
                assert_eq!(decision.reason, Some(MANAGED_INSTALL_DISABLED));
                assert!(decision.require().is_err());
            }
        }
    }

    /// A native contract that passes every per-contract check.
    fn authorized_contract(adapter: &Adapter) -> crate::native::InstallContract {
        let repository = adapter
            .upstream
            .as_deref()
            .and_then(crate::lifecycle::github_repo)
            .expect("reviewed CNF descriptors name their upstream");
        crate::native::InstallContract {
            entry_point: "run".into(),
            archives: [("runtime-linux-FULL.tar.gz".to_owned(), "a".repeat(64))].into(),
            authorization: Some(crate::native::UpstreamAuthorization {
                repository,
                license: "GPL-3.0-only".into(),
                review: "synthetic review record".into(),
            }),
            ..Default::default()
        }
    }

    #[test]
    fn an_enabled_policy_still_requires_reviewed_metadata_and_a_contract() {
        let enabled = LifecyclePolicy {
            managed_install: true,
        };
        let mut adapter = adapter("cnf-v117-amd");
        assert_eq!(
            ManagedInstall::decide(enabled, ContractSource::Reviewed, &adapter).reason,
            Some(MANAGED_INSTALL_NO_CONTRACT)
        );
        adapter.native_install = Some(authorized_contract(&adapter));
        for source in [
            ContractSource::Imported,
            ContractSource::UserSupplied,
            ContractSource::Managed,
        ] {
            assert_eq!(
                ManagedInstall::decide(enabled, source, &adapter).reason,
                Some(MANAGED_INSTALL_UNREVIEWED)
            );
        }
        let decision = ManagedInstall::decide(enabled, ContractSource::Reviewed, &adapter);
        assert!(decision.eligible && decision.require().is_ok());
    }

    #[test]
    fn an_enabled_policy_judges_each_contract_on_its_authorization_and_pins() {
        let enabled = LifecyclePolicy {
            managed_install: true,
        };
        let base = adapter("cnf-v117-amd");
        let decide = |change: &dyn Fn(&mut Adapter)| {
            let mut adapter = base.clone();
            adapter.native_install = Some(authorized_contract(&adapter));
            change(&mut adapter);
            ManagedInstall::decide(enabled, ContractSource::Reviewed, &adapter).reason
        };
        fn contract(adapter: &mut Adapter) -> &mut crate::native::InstallContract {
            adapter.native_install.as_mut().unwrap()
        }
        assert_eq!(decide(&|_| {}), None);
        // No permission record, or one for another repository.
        assert_eq!(
            decide(&|a| contract(a).authorization = None),
            Some(MANAGED_INSTALL_UNAUTHORIZED)
        );
        assert_eq!(
            decide(
                &|a| contract(a).authorization.as_mut().unwrap().repository = "someone/else".into()
            ),
            Some(MANAGED_INSTALL_UNAUTHORIZED)
        );
        assert_eq!(
            decide(&|a| contract(a).authorization.as_mut().unwrap().review = " ".into()),
            Some(MANAGED_INSTALL_UNAUTHORIZED)
        );
        assert_eq!(
            decide(&|a| a.upstream = None),
            Some(MANAGED_INSTALL_UNAUTHORIZED)
        );
        // No reviewed archive pin, a malformed one, or no executable pin.
        assert_eq!(
            decide(&|a| contract(a).archives.clear()),
            Some(MANAGED_INSTALL_UNPINNED)
        );
        assert_eq!(
            decide(&|a| {
                contract(a)
                    .archives
                    .insert("other.tar.gz".into(), "upstream".into());
            }),
            Some(MANAGED_INSTALL_UNPINNED)
        );
        assert_eq!(
            decide(&|a| a.binary_hash.clear()),
            Some(MANAGED_INSTALL_UNPINNED)
        );
    }

    #[test]
    fn runtime_contract_serializes_for_the_frontend() {
        let runtime = crate::registry::Runtime {
            installation: None,
            adapter: adapter("cnf-v117-amd"),
            root: PathBuf::from("/srv/Games"),
            origin: Origin::External,
            trust: Trust::Official,
            version: "1".into(),
            distribution: crate::native::Distribution::Legacy,
        };
        let contract = RuntimeContract::of(&runtime, LifecyclePolicy::CURRENT);
        let json = serde_json::to_value(&contract).unwrap();
        assert_eq!(json["version"], RUNTIME_CONTRACT_VERSION);
        assert_eq!(json["installationId"], "cnf-v117-amd.037de6c51b5e8012");
        assert_eq!(json["source"], "reviewed");
        assert_eq!(json["managedInstall"]["eligible"], false);
        assert!(json["paths"]["protected"].as_array().unwrap().len() >= 2);
    }
}

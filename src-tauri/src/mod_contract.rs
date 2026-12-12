//! Typed, reviewed mod capability and the restricted launch contribution
//! shared by runtime lifecycle and mod management (RUNTIME-MOD-CONTRACT §2,
//! §8).
//!
//! A mod contract is compiled-in reviewed compatibility metadata, never a
//! descriptor field: a user, imported or managed descriptor cannot declare
//! one, and the managed-store location grants nothing. Mod support stays
//! unavailable until both a reviewed contract exists for the exact reviewed
//! wrapper **and** [`ModPolicy::CURRENT`] records that the mechanism was
//! independently verified end to end. Neither is true today (M01: every
//! reviewed CNF wrapper sets `LARP_NO_MODS=1`; VIctory has no loader).
//!
//! Launch never receives free-form environment, arguments or executables
//! from mod management. It receives a [`ModLaunch`], which
//! [`ModLaunch::authorize`] turns into an [`AuthorizedModLaunch`] only after
//! checking the contract, the deployment location and its digest.

use crate::adapters::{Adapter, safe_relative};
use crate::contract::{ContractSource, InstallationId, PathClass, PathPolicy};
use serde::Serialize;
use std::path::{Path, PathBuf};

/// The mechanisms M01 found. Adding one requires new research and review.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ModMechanism {
    /// `larp.exe` loads top-level `.dll`/`.asi` files from its `mods` folders.
    CnfNativePlugins,
}

/// Where the reviewed modded wrapper exposes the staged mods folder. A fixed
/// set of sandbox mount points, never a path chosen at run time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SandboxMount {
    /// Read-only bind at `/app-cnf/mods`; the other loader folders masked.
    CnfAppMods,
}

impl SandboxMount {
    pub fn path(self) -> &'static str {
        match self {
            Self::CnfAppMods => "/app-cnf/mods",
        }
    }
}

/// Load order as the runtime defines it. Only the runtime decides; the
/// launcher displays it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum LoadOrder {
    /// File-name byte order inside one folder; first case-insensitive name wins.
    FileNameBytes,
}

/// Mutable state a modded session uses instead of the vanilla state, so a
/// modded session can never write vanilla saves or caches.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModdedState {
    pub save_path: String,
    pub cache_root: String,
    /// Save profile name used for backups of the modded state.
    pub profile: String,
}

/// The reviewed modded launch mode.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModdedLaunch {
    pub wrapper: String,
    pub wrapper_hash: String,
    pub mount: SandboxMount,
    pub state: ModdedState,
}

/// A reviewed mod contract for one adapter and its exact reviewed wrapper.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModContract {
    pub adapter_id: String,
    pub family: crate::adapters::Family,
    /// Reviewed runtime release, e.g. `1.2.4-amd`.
    pub release: String,
    /// The vanilla wrapper hash this contract was reviewed against.
    pub reviewed_wrapper_hash: String,
    pub mechanism: ModMechanism,
    /// Lower-case file extensions the loader accepts.
    pub formats: Vec<String>,
    /// Only x64 PE32+ DLLs load into the runtime process.
    pub architecture: &'static str,
    pub load_order: LoadOrder,
    /// Lower-case plugin hosts that load `.asi` files beside them.
    pub asi_hosts: Vec<String>,
    pub modded: ModdedLaunch,
    /// Native code always needs explicit, digest-bound consent.
    pub requires_consent: bool,
    /// Review record (e.g. a document and commit) for the contract.
    pub review: String,
}

/// Compiled-in switch: has a mod mechanism been independently verified end
/// to end (M07)? Not user-configurable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModPolicy {
    pub verified: bool,
}

impl ModPolicy {
    pub const CURRENT: Self = Self { verified: false };
}

/// Reviewed mod contracts. Empty until a modded wrapper is reviewed (S3).
pub fn reviewed_contracts() -> Vec<ModContract> {
    Vec::new()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ModUnavailable {
    /// The contract is for a different (or changed) wrapper.
    WrapperMismatch,
    /// Only bundled reviewed metadata may enable mods.
    NotReviewed,
    /// Reviewed, but not yet verified end to end.
    NotVerified,
    /// The contract breaks a safety rule (see [`ModContract::validate`]).
    Invalid,
}

impl ModUnavailable {
    pub fn reason(self) -> &'static str {
        match self {
            Self::WrapperMismatch => {
                "The mod contract was reviewed for a different launch wrapper."
            }
            Self::NotReviewed => "Only runtimes with reviewed compatibility metadata can use mods.",
            Self::NotVerified => "Mod loading for this runtime has not been verified yet.",
            Self::Invalid => "The mod contract for this runtime is not safe to use.",
        }
    }
}

/// Mod support for one installation.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "state")]
pub enum ModSupport {
    /// No reviewed mod contract exists for this runtime.
    #[default]
    Undeclared,
    Unavailable {
        why: ModUnavailable,
        reason: &'static str,
    },
    Available {
        contract: Box<ModContract>,
    },
}

impl ModSupport {
    pub fn contract(&self) -> Option<&ModContract> {
        match self {
            Self::Available { contract } => Some(contract),
            _ => None,
        }
    }

    fn unavailable(why: ModUnavailable) -> Self {
        Self::Unavailable {
            why,
            reason: why.reason(),
        }
    }

    pub fn derive(
        source: ContractSource,
        adapter: &Adapter,
        policy: ModPolicy,
        contracts: &[ModContract],
    ) -> Self {
        let Some(contract) = contracts.iter().find(|c| c.adapter_id == adapter.id) else {
            return Self::Undeclared;
        };
        if !source.reviewed() {
            return Self::unavailable(ModUnavailable::NotReviewed);
        }
        if contract.reviewed_wrapper_hash != adapter.wrapper_hash {
            return Self::unavailable(ModUnavailable::WrapperMismatch);
        }
        if contract.validate(adapter).is_err() {
            return Self::unavailable(ModUnavailable::Invalid);
        }
        if !policy.verified {
            return Self::unavailable(ModUnavailable::NotVerified);
        }
        Self::Available {
            contract: Box::new(contract.clone()),
        }
    }
}

fn is_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl ModContract {
    /// Safety rules every reviewed contract must meet.
    pub fn validate(&self, adapter: &Adapter) -> Result<(), String> {
        let modded = &self.modded;
        if self.adapter_id != adapter.id
            || self.family != adapter.family
            || adapter.release.as_deref() != Some(self.release.as_str())
        {
            return Err("The contract names another adapter or release".into());
        }
        if !self.requires_consent {
            return Err("Native mods always require execution consent".into());
        }
        if self.formats.is_empty()
            || self
                .formats
                .iter()
                .any(|f| !matches!(f.as_str(), "dll" | "asi"))
        {
            return Err("Unsupported mod formats".into());
        }
        if self.review.trim().is_empty() {
            return Err("A mod contract needs a review record".into());
        }
        if !safe_relative(&modded.wrapper) || !is_sha256(&modded.wrapper_hash) {
            return Err("The modded wrapper must be a pinned runtime-relative file".into());
        }
        if modded.wrapper == adapter.wrapper || modded.wrapper_hash == adapter.wrapper_hash {
            return Err("The modded wrapper must differ from the vanilla wrapper".into());
        }
        let state = &modded.state;
        for path in [&state.save_path, &state.cache_root] {
            if !safe_relative(path) {
                return Err(format!("Unsafe modded state path: {path}"));
            }
        }
        if !crate::storage::id(&state.profile) || state.profile == adapter.profile {
            return Err("Modded sessions need their own save profile".into());
        }
        // Modded mutable state must be separate from vanilla state and from
        // every protected path.
        let policy = PathPolicy::of(adapter);
        for path in [&state.save_path, &state.cache_root] {
            let candidate = Path::new(path);
            if policy
                .state
                .iter()
                .any(|s| candidate.starts_with(s) || Path::new(s).starts_with(candidate))
            {
                return Err(format!("{path} overlaps vanilla state"));
            }
            if policy.classify(path)? == PathClass::Protected {
                return Err(format!("{path} is a protected path"));
            }
        }
        Ok(())
    }
}

/// What mod management contributes to one launch. Built under the engine
/// mutex at spawn time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModLaunch {
    Vanilla,
    Modded {
        installation: InstallationId,
        /// Deployment generation directory under the launcher's mod data.
        deployment: PathBuf,
        /// `storage::tree_digest` of the deployment, recorded at deploy time.
        digest: String,
        /// Every plugin digest in the deployment has execution consent.
        consented: bool,
    },
}

/// Implemented by mod management; consumed by launch.
pub trait LaunchContribution {
    fn for_launch(&self, installation: &InstallationId) -> Result<ModLaunch, String>;
}

/// A modded launch that passed every check. Only this type may reach the
/// session builder (S7, not wired yet).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuthorizedModLaunch {
    pub source: PathBuf,
    pub mount: SandboxMount,
    pub wrapper: String,
    pub wrapper_hash: String,
    pub state: ModdedState,
}

pub const MODDED_LAUNCH_UNAVAILABLE: &str =
    "Modded sessions are not available for this runtime. Vanilla play is unaffected.";

impl ModLaunch {
    /// Checks a modded launch against the installation's mod support and the
    /// deployment root (`<data>/mods/deploy`). Vanilla always passes.
    pub fn authorize(
        &self,
        installation: &InstallationId,
        support: &ModSupport,
        deploy_root: &Path,
    ) -> Result<Option<AuthorizedModLaunch>, String> {
        let Self::Modded {
            installation: target,
            deployment,
            digest,
            consented,
        } = self
        else {
            return Ok(None);
        };
        let contract = support.contract().ok_or(MODDED_LAUNCH_UNAVAILABLE)?;
        if target != installation {
            return Err("The mod deployment belongs to another installation".into());
        }
        if !consented {
            return Err("Allow the mods' native code to run before a modded session".into());
        }
        let relative = deployment
            .strip_prefix(deploy_root)
            .map_err(|_| "The mod deployment is outside the launcher's mod folder")?;
        let resolved = crate::archive::resolve_below(
            deploy_root,
            relative.to_str().ok_or("Invalid deployment path")?,
        )?;
        if !std::fs::symlink_metadata(&resolved).is_ok_and(|m| m.is_dir()) {
            return Err("The mod deployment folder is missing".into());
        }
        let actual = crate::storage::tree_digest(&resolved).map_err(|e| e.to_string())?;
        if &actual != digest {
            return Err("The mod deployment changed after it was prepared; deploy it again".into());
        }
        Ok(Some(AuthorizedModLaunch {
            source: resolved,
            mount: contract.modded.mount,
            wrapper: contract.modded.wrapper.clone(),
            wrapper_hash: contract.modded.wrapper_hash.clone(),
            state: contract.modded.state.clone(),
        }))
    }
}

/// Lifecycle changes that affect an installation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallationChange {
    /// A different installation of the runtime became active. Each
    /// installation keeps its own state; nothing moves between them.
    Activate,
    /// A managed installation was replaced by a verified new generation of
    /// the same release.
    Repair,
    /// A detached installation was re-attached at a new root under its
    /// original identity. `executable_identical` is true only when the new
    /// executable matches a digest recorded for this installation (its
    /// acceptance or, without one, the reviewed pin). Unknown is `false`, so
    /// consent tied to an executable never carries over silently.
    Relocate { executable_identical: bool },
    /// A managed installation's files were removed. Its records stay and it
    /// is shown as detached.
    Remove,
}

/// Implemented by mod management; called by the lifecycle under the
/// operation lease, after the session check and before any file or record
/// changes. `before_change` may refuse and the operation then changes
/// nothing. It is called for `Activate`, `Repair` and `Remove`; relocation is
/// reported only through `after_change`, because its outcome is known only
/// once the new executable has been hashed. `after_change` is called once the
/// change and its records are saved.
pub trait InstallationEvents {
    fn before_change(
        &self,
        installation: &InstallationId,
        change: InstallationChange,
    ) -> Result<(), String>;
    /// `old` and `new` differ only for relocation (same persisted identity,
    /// new root) and activation (different installations).
    fn after_change(&self, old: &InstallationId, new: &InstallationId, change: InstallationChange);
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::adapters::roster;
    use crate::registry::Origin;

    fn adapter() -> Adapter {
        roster(false)
            .into_iter()
            .find(|a| a.id == "cnf-v124-amd")
            .unwrap()
    }

    /// A synthetic contract shaped like the S3 request. Not registered.
    pub(crate) fn synthetic(adapter: &Adapter) -> ModContract {
        ModContract {
            adapter_id: adapter.id.clone(),
            family: adapter.family,
            release: adapter.release.clone().unwrap(),
            reviewed_wrapper_hash: adapter.wrapper_hash.clone(),
            mechanism: ModMechanism::CnfNativePlugins,
            formats: vec!["dll".into(), "asi".into()],
            architecture: "x64",
            load_order: LoadOrder::FileNameBytes,
            asi_hosts: vec![],
            modded: ModdedLaunch {
                wrapper: "cnf-eval/runtime/launch-cnf-v124-modded.sh".into(),
                wrapper_hash: "0".repeat(64),
                mount: SandboxMount::CnfAppMods,
                state: ModdedState {
                    save_path: "cnf-eval/runtime/state/data-v124-modded".into(),
                    cache_root: "cnf-eval/runtime/state/cache-v124-modded".into(),
                    profile: "cnf-v124-modded".into(),
                },
            },
            requires_consent: true,
            review: "synthetic test contract".into(),
        }
    }

    #[test]
    fn no_runtime_has_mod_support_today() {
        assert!(reviewed_contracts().is_empty());
        const { assert!(!ModPolicy::CURRENT.verified) };
        for adapter in roster(true) {
            let support = ModSupport::derive(
                ContractSource::Reviewed,
                &adapter,
                ModPolicy::CURRENT,
                &reviewed_contracts(),
            );
            assert_eq!(support, ModSupport::Undeclared, "{}", adapter.id);
        }
    }

    #[test]
    fn a_contract_needs_review_a_matching_wrapper_and_verification() {
        let adapter = adapter();
        let contracts = [synthetic(&adapter)];
        let verified = ModPolicy { verified: true };
        let derive = |source, policy| ModSupport::derive(source, &adapter, policy, &contracts);
        assert!(
            derive(ContractSource::Reviewed, verified)
                .contract()
                .is_some()
        );
        for source in [
            ContractSource::Imported,
            ContractSource::UserSupplied,
            ContractSource::Managed,
        ] {
            assert!(matches!(
                derive(source, verified),
                ModSupport::Unavailable {
                    why: ModUnavailable::NotReviewed,
                    ..
                }
            ));
        }
        assert!(matches!(
            derive(ContractSource::Reviewed, ModPolicy::CURRENT),
            ModSupport::Unavailable {
                why: ModUnavailable::NotVerified,
                ..
            }
        ));
        let mut changed = adapter.clone();
        changed.wrapper_hash = "f".repeat(64);
        assert!(matches!(
            ModSupport::derive(ContractSource::Reviewed, &changed, verified, &contracts),
            ModSupport::Unavailable {
                why: ModUnavailable::WrapperMismatch,
                ..
            }
        ));
    }

    #[test]
    fn contracts_must_separate_modded_state_and_keep_consent() {
        let adapter = adapter();
        assert!(synthetic(&adapter).validate(&adapter).is_ok());
        let mut shared = synthetic(&adapter);
        shared.modded.state.save_path = adapter.save_path.clone();
        assert!(
            shared
                .validate(&adapter)
                .unwrap_err()
                .contains("vanilla state")
        );
        let mut protected = synthetic(&adapter);
        protected.modded.state.cache_root = adapter.binary.clone();
        assert!(protected.validate(&adapter).is_err());
        let mut same_profile = synthetic(&adapter);
        same_profile.modded.state.profile = adapter.profile.clone();
        assert!(same_profile.validate(&adapter).is_err());
        let mut same_wrapper = synthetic(&adapter);
        same_wrapper.modded.wrapper = adapter.wrapper.clone();
        assert!(same_wrapper.validate(&adapter).is_err());
        let mut release = synthetic(&adapter);
        release.release = "1.2.3-amd".into();
        assert!(release.validate(&adapter).is_err());
        let mut no_consent = synthetic(&adapter);
        no_consent.requires_consent = false;
        assert!(no_consent.validate(&adapter).is_err());
        let mut exe = synthetic(&adapter);
        exe.formats.push("exe".into());
        assert!(exe.validate(&adapter).is_err());
    }

    /// The hook traits are object-safe and usable by both milestones.
    #[test]
    fn hook_traits_are_implementable() {
        struct Vanilla;
        impl LaunchContribution for Vanilla {
            fn for_launch(&self, _: &InstallationId) -> Result<ModLaunch, String> {
                Ok(ModLaunch::Vanilla)
            }
        }
        struct RefuseRemoval;
        impl InstallationEvents for RefuseRemoval {
            fn before_change(
                &self,
                _: &InstallationId,
                change: InstallationChange,
            ) -> Result<(), String> {
                if change == InstallationChange::Remove {
                    Err("mods deployed".into())
                } else {
                    Ok(())
                }
            }
            fn after_change(&self, _: &InstallationId, _: &InstallationId, _: InstallationChange) {}
        }
        let id = InstallationId::parse("cnf-v124-amd.0123456789abcdef").unwrap();
        let contribution: &dyn LaunchContribution = &Vanilla;
        assert_eq!(contribution.for_launch(&id), Ok(ModLaunch::Vanilla));
        let events: &dyn InstallationEvents = &RefuseRemoval;
        assert!(
            events
                .before_change(&id, InstallationChange::Remove)
                .is_err()
        );
        assert!(
            events
                .before_change(&id, InstallationChange::Repair)
                .is_ok()
        );
        for change in [
            InstallationChange::Activate,
            InstallationChange::Relocate {
                executable_identical: false,
            },
        ] {
            events.after_change(&id, &id, change);
        }
    }

    #[test]
    fn launch_authorization_checks_contract_location_digest_and_consent() {
        let adapter = adapter();
        let temp = tempfile::tempdir().unwrap();
        let deploy_root = temp.path().join("mods/deploy");
        let generation = deploy_root.join("gen-1");
        std::fs::create_dir_all(&generation).unwrap();
        std::fs::write(generation.join("example.asi"), b"synthetic").unwrap();
        let digest = crate::storage::tree_digest(&generation).unwrap();
        let installation =
            InstallationId::derive(&adapter.id, Origin::External, Path::new("/srv/runtime"));
        let support = ModSupport::Available {
            contract: Box::new(synthetic(&adapter)),
        };
        let launch = |deployment: PathBuf, digest: &str, consented| ModLaunch::Modded {
            installation: installation.clone(),
            deployment,
            digest: digest.into(),
            consented,
        };
        assert_eq!(
            ModLaunch::Vanilla.authorize(&installation, &ModSupport::Undeclared, &deploy_root),
            Ok(None)
        );
        let ok = launch(generation.clone(), &digest, true)
            .authorize(&installation, &support, &deploy_root)
            .unwrap()
            .unwrap();
        assert_eq!(ok.mount.path(), "/app-cnf/mods");
        assert_eq!(ok.state.profile, "cnf-v124-modded");
        assert_eq!(
            launch(generation.clone(), &digest, true)
                .authorize(&installation, &ModSupport::Undeclared, &deploy_root)
                .unwrap_err(),
            MODDED_LAUNCH_UNAVAILABLE
        );
        assert!(
            launch(generation.clone(), &digest, false)
                .authorize(&installation, &support, &deploy_root)
                .is_err()
        );
        assert!(
            launch(temp.path().to_path_buf(), &digest, true)
                .authorize(&installation, &support, &deploy_root)
                .is_err()
        );
        let other = InstallationId::derive(&adapter.id, Origin::External, Path::new("/srv/other"));
        assert!(
            launch(generation.clone(), &digest, true)
                .authorize(&other, &support, &deploy_root)
                .is_err()
        );
        std::fs::write(generation.join("example.asi"), b"tampered").unwrap();
        assert!(
            launch(generation.clone(), &digest, true)
                .authorize(&installation, &support, &deploy_root)
                .unwrap_err()
                .contains("changed")
        );
        let link = deploy_root.join("gen-link");
        std::os::unix::fs::symlink(&generation, &link).unwrap();
        assert!(
            launch(link, &digest, true)
                .authorize(&installation, &support, &deploy_root)
                .is_err()
        );
    }
}

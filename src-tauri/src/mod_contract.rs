//! Typed, reviewed mod capability and the restricted launch contribution
//! (RUNTIME-MOD-CONTRACT §2, §8).
//!
//! A reviewed mod contract is compiled-in compatibility metadata. It is
//! bound to one runtime release, its executable digest, its vanilla and
//! modded wrapper digests and a contract revision, and it is available only
//! when [`verified_contracts`] holds an exact record of a successful
//! real-runtime acceptance for all of them.
//!
//! A runtime the user trusted (user-supplied or imported) may instead
//! declare that its own wrapper loads mods (`"mods"` in its descriptor). Its
//! contract is [`ModContract::declared`]: the same wrapper the user trusted
//! runs the modded session with launcher-owned state folders, and the
//! launcher relies on that wrapper, not on a review, to keep vanilla and
//! modded state apart. Code consent applies the same way to both.
//!
//! Launch never receives free-form environment, arguments or executables
//! from mod management. It receives a [`ModLaunch`], which
//! [`ModLaunch::authorize`] turns into an [`AuthorizedModLaunch`] only after
//! checking the contract, the deployment location and its digest.

use crate::adapters::{Adapter, safe_relative};
use crate::cancel::CancelToken;
use crate::contract::{ContractSource, InstallationId, PathClass, PathPolicy};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// The mechanisms M01 found. Adding one requires new research and review.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ModMechanism {
    /// `larp.exe` loads top-level `.dll`/`.asi` files from its `mods` folders.
    CnfNativePlugins,
    /// The trusted runtime's own wrapper loads the mods it is given
    /// (`"mods"` in a user descriptor); not reviewed by the launcher.
    RuntimeDeclared,
}

/// Where the reviewed modded wrapper exposes the staged mods folder. A fixed
/// set of sandbox mount points, never a path chosen at run time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SandboxMount {
    /// Read-only bind at `/app-cnf/mods`; the other loader folders masked.
    CnfAppMods,
    /// No launcher sandbox: the declaring runtime's wrapper places the mods.
    RuntimeDefined,
}

impl SandboxMount {
    pub fn path(self) -> &'static str {
        match self {
            Self::CnfAppMods => "/app-cnf/mods",
            Self::RuntimeDefined => "",
        }
    }
}

/// How a deployment lays out the mods it is built from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ModLayout {
    /// Every mod's files side by side in one folder (CNF's `.dll`/`.asi`
    /// loader reads the top level of one folder).
    #[default]
    Flat,
    /// Each mod in its own folder named after its ID (PengVIn's native
    /// packages: a folder with `mod.toml` and its `.so`).
    Packages,
}

impl ModLayout {
    /// The layout a loader of these formats reads.
    pub fn for_formats(formats: &[String]) -> Self {
        if formats.iter().any(|format| format == "so") {
            Self::Packages
        } else {
            Self::Flat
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

/// What a writable location holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
// Reviewed-contract vocabulary; the one verified contract uses part of it.
#[cfg_attr(not(test), allow(dead_code))]
pub enum StateKind {
    Saves,
    Cache,
    ShaderCache,
    WinePrefix,
    Config,
    Logs,
    /// The loader's own writable folder inside the mods folder (PengVIn's
    /// `.pengvin/`), kept per mod profile.
    ModData,
    /// Any other location the session writes, such as telemetry or captures.
    Other,
}

impl StateKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Saves => "saves",
            Self::Cache => "cache",
            Self::ShaderCache => "shader-cache",
            Self::WinePrefix => "wine-prefix",
            Self::Config => "config",
            Self::Logs => "logs",
            Self::ModData => "mod-data",
            Self::Other => "other",
        }
    }
}

/// What a writable path is relative to inside the session.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
// Reviewed-contract vocabulary; the one verified contract uses part of it.
#[cfg_attr(not(test), allow(dead_code))]
pub enum StateAnchor {
    /// The installation root.
    Installation,
    /// The session's home directory, for state a wrapper keeps outside the
    /// installation (for example a Wine prefix or XDG config).
    Home,
    /// The mods folder the session loads (`VI_MOD_DEPLOYMENT`), for a
    /// loader that writes inside it.
    Mods,
}

/// One location a session writes. A modded session gets its own
/// launcher-owned directory bound at this location instead.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StateSlot {
    pub kind: StateKind,
    pub anchor: StateAnchor,
    /// Relative to the anchor, as the vanilla session uses it.
    pub path: String,
}

/// The reviewed answer to "does this runtime use a Wine prefix?". It must
/// be stated either way, so a prefix can never be left shared by omission.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
// Reviewed-contract vocabulary; the one verified contract uses part of it.
#[cfg_attr(not(test), allow(dead_code))]
pub enum WinePrefix {
    /// Reviewed: the runtime runs without a Wine prefix.
    NotUsed,
    /// The prefix is the `WinePrefix` slot; a modded session gets its own.
    Isolated,
}

/// Every piece of mutable state a session can write, so a modded session
/// never writes vanilla saves, caches, Wine prefixes, configuration or logs.
/// The reviewed modded wrapper binds a separate launcher-owned directory at
/// each slot (see [`ModdedState::bindings`]); the vanilla locations are never
/// mounted into a modded session.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModdedState {
    pub slots: Vec<StateSlot>,
    pub wine_prefix: WinePrefix,
    /// Save profile prefix for backups of modded saves; the mod profile is
    /// appended (see [`ModdedState::backup_profile`]).
    pub profile: String,
}

/// A launcher-owned directory bound at one state slot for a modded session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StateBinding {
    pub slot: StateSlot,
    /// Below the authorized state root; created by the session builder.
    pub source: PathBuf,
}

impl ModdedState {
    /// Checks the declaration against the adapter's paths: every vanilla
    /// state path is covered, nothing protected or nested is declared, there
    /// is one save slot and the Wine prefix is declared either way.
    pub fn validate(&self, adapter: &Adapter) -> Result<(), String> {
        if !crate::storage::id(&self.profile) || self.profile == adapter.profile {
            return Err("Modded sessions need their own save profile".into());
        }
        let saves = self
            .slots
            .iter()
            .filter(|slot| slot.kind == StateKind::Saves)
            .count();
        if saves != 1 {
            return Err("A modded state declaration needs exactly one save location".into());
        }
        let prefixes = self
            .slots
            .iter()
            .filter(|slot| slot.kind == StateKind::WinePrefix)
            .count();
        match (self.wine_prefix, prefixes) {
            (WinePrefix::NotUsed, 0) | (WinePrefix::Isolated, 1) => {}
            _ => {
                return Err(
                    "The Wine prefix must be declared as one isolated location or as not used"
                        .into(),
                );
            }
        }
        let policy = PathPolicy::of(adapter);
        for slot in &self.slots {
            if !safe_relative(&slot.path) {
                return Err(format!("Unsafe modded state path: {}", slot.path));
            }
            if slot.anchor == StateAnchor::Installation
                && policy.classify(&slot.path)? == PathClass::Protected
            {
                return Err(format!("{} is a protected path", slot.path));
            }
        }
        for (index, slot) in self.slots.iter().enumerate() {
            let nested = self.slots[index + 1..].iter().any(|other| {
                other.anchor == slot.anchor
                    && (Path::new(&other.path).starts_with(&slot.path)
                        || Path::new(&slot.path).starts_with(&other.path))
            });
            if nested {
                return Err(format!("{} overlaps another state location", slot.path));
            }
        }
        // Every location the vanilla session writes inside the installation
        // must be shadowed, or the modded session would share it.
        for state in &policy.state {
            let covered = self.slots.iter().any(|slot| {
                slot.anchor == StateAnchor::Installation && Path::new(state).starts_with(&slot.path)
            });
            if !covered {
                return Err(format!(
                    "The modded state declaration does not cover the vanilla state path {state}"
                ));
            }
        }
        Ok(())
    }

    /// The launcher-owned directory for each slot below `state_root`
    /// (`<data>/mod-state/<installation>/<mod profile>`). Names depend only on
    /// the slot order and kind, so they are stable across sessions.
    pub fn bindings(&self, state_root: &Path) -> Vec<StateBinding> {
        self.slots
            .iter()
            .enumerate()
            .map(|(index, slot)| StateBinding {
                slot: slot.clone(),
                source: state_root.join(format!("{index:02}-{}", slot.kind.name())),
            })
            .collect()
    }

    /// Save-backup profile for one mod profile: `<profile>-<mod profile>`.
    pub fn backup_profile(&self, mod_profile: &str) -> Result<String, String> {
        let name = format!("{}-{mod_profile}", self.profile);
        if !crate::storage::id(mod_profile) || !crate::storage::id(&name) {
            return Err("Invalid mod profile name".into());
        }
        Ok(name)
    }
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
    /// The runtime executable digest this contract was reviewed against. A
    /// modded session refuses any other executable, even one the user
    /// accepted for vanilla play.
    pub binary_hash: String,
    /// The vanilla wrapper hash this contract was reviewed against.
    pub reviewed_wrapper_hash: String,
    /// Contract revision. Any change to the contract or its modded wrapper is
    /// a new revision and needs its own acceptance.
    pub revision: u32,
    pub mechanism: ModMechanism,
    /// Lower-case file extensions the loader accepts.
    pub formats: Vec<String>,
    /// Only x64 PE32+ DLLs load into the runtime process.
    pub architecture: &'static str,
    pub load_order: LoadOrder,
    /// Lower-case plugin hosts that load `.asi` files beside them.
    pub asi_hosts: Vec<String>,
    /// How the deployment folder is laid out for the loader.
    pub layout: ModLayout,
    /// The loader's writable folder inside the mods folder, if it has one.
    /// The deployment holds an empty folder of this name for the wrapper to
    /// bind the `ModData` slot onto.
    pub mods_state_dir: Option<String>,
    pub modded: ModdedLaunch,
    /// Runtime-local inputs the modded wrapper binds into the sandbox besides
    /// the executable. A modded session starts only while every one of them
    /// is present with exactly these bytes (`session.rs`, before spawn).
    pub protected_inputs: Vec<ProtectedInput>,
    /// Native code always needs explicit, digest-bound consent.
    pub requires_consent: bool,
    /// Review record (e.g. a document and commit) for the contract.
    pub review: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum InputKind {
    /// One regular file; `digest` is its SHA-256.
    File,
    /// A folder of regular files only; `digest` is
    /// [`crate::adapters::shader_digest`] over every path, size and byte, so
    /// an added, removed, changed or linked file is a mismatch.
    Tree,
}

/// One runtime-local input of a mod contract, relative to the installation
/// root. No part of the path may be a link.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProtectedInput {
    pub kind: InputKind,
    pub path: String,
    pub files: usize,
    pub digest: String,
}

impl ProtectedInput {
    fn tree(path: &str, files: usize, digest: &str) -> Self {
        Self {
            kind: InputKind::Tree,
            path: path.into(),
            files,
            digest: digest.into(),
        }
    }

    fn file(path: &str, digest: &str) -> Self {
        Self {
            kind: InputKind::File,
            path: path.into(),
            files: 1,
            digest: digest.into(),
        }
    }

    /// Fails closed when the input is missing, linked or has other bytes.
    pub fn verify(&self, root: &Path) -> Result<(), String> {
        let refused = || {
            format!(
                "A runtime file the mod contract protects is missing or changed: {}. \
                 Restore the installation's reviewed files; vanilla play is unaffected.",
                self.path
            )
        };
        let path = Path::new(&self.path);
        let matches = match self.kind {
            InputKind::File => {
                let parent = path.parent().unwrap_or(Path::new(""));
                let name = path.file_name().ok_or_else(refused)?;
                crate::storage::checked_dir(root, parent)
                    .and_then(|dir| crate::adapters::hash_file(&dir.join(name)))
                    .is_ok_and(|digest| digest == self.digest)
            }
            InputKind::Tree => crate::storage::checked_dir(root, path)
                .and_then(|dir| crate::adapters::shader_digest(&dir))
                .is_ok_and(|(files, digest)| files == self.files && digest == self.digest),
        };
        if matches { Ok(()) } else { Err(refused()) }
    }
}

/// SHA-256 over a contract's protected inputs in order, one line each:
/// `<file|tree> <path> <files> <digest>`. A verification record binds it.
pub fn protected_inputs_digest(inputs: &[ProtectedInput]) -> String {
    use sha2::{Digest, Sha256};
    let mut sha = Sha256::new();
    for input in inputs {
        let kind = match input.kind {
            InputKind::File => "file",
            InputKind::Tree => "tree",
        };
        sha.update(format!(
            "{kind} {} {} {}\n",
            input.path, input.files, input.digest
        ));
    }
    format!("{:x}", sha.finalize())
}

/// The exact record of a successful real-runtime acceptance (M07) of one
/// contract revision. Every field must match the contract.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContractVerification {
    pub adapter_id: String,
    pub release: String,
    pub binary_hash: String,
    pub wrapper_hash: String,
    pub modded_wrapper_hash: String,
    /// [`protected_inputs_digest`] of the contract's protected inputs.
    pub protected_inputs: String,
    pub revision: u32,
    /// Where the acceptance evidence is recorded.
    pub acceptance: String,
}

impl ContractVerification {
    /// The record that would verify exactly `contract`.
    pub fn of(contract: &ModContract, acceptance: &str) -> Self {
        Self {
            adapter_id: contract.adapter_id.clone(),
            release: contract.release.clone(),
            binary_hash: contract.binary_hash.clone(),
            wrapper_hash: contract.reviewed_wrapper_hash.clone(),
            modded_wrapper_hash: contract.modded.wrapper_hash.clone(),
            protected_inputs: protected_inputs_digest(&contract.protected_inputs),
            revision: contract.revision,
            acceptance: acceptance.into(),
        }
    }

    pub fn verifies(&self, contract: &ModContract) -> bool {
        *self == Self::of(contract, &self.acceptance)
    }
}

/// Successful real-runtime acceptances. An entry is added only with its
/// acceptance record and the owner's approval, never because a build was
/// attested. Exactly one: `cnf-v124-amd@3`, approved on 2026-12-13 as
/// proposed in docs/archive/v0.8.0-dev.5-m07-regression.md.
pub fn verified_contracts() -> Vec<ContractVerification> {
    vec![ContractVerification {
        adapter_id: "cnf-v124-amd".into(),
        release: "1.2.4-amd".into(),
        binary_hash: "57f74952e7c90f97dff19777ba7f798608616a9b52e315d65ded6b84932bd03e".into(),
        wrapper_hash: "a592fc2700797efbcae4952aa82939029ce8394feff61593e585883d89acd91f".into(),
        modded_wrapper_hash: "8fa6296ce2410b11a4e75f8026d533614da0e64e92db424393414322f7d6aa29"
            .into(),
        protected_inputs: "fcbb6f41183f3eeba88d8de39a729933406f9bb8d56e6240f40f54b71b7c4f42".into(),
        revision: 3,
        acceptance: "docs/archive/v0.8.0-dev.4-m07-acceptance.md, docs/archive/v0.8.0-dev.5-m07-regression.md"
            .into(),
    }]
}

/// What may verify a reviewed contract: exact acceptance records. Nothing a
/// user configures can verify one (a trusted runtime's own declaration is
/// [`ModContract::declared`], never a reviewed contract).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModPolicy {
    /// Exact acceptance records ([`verified_contracts`] in production).
    pub verified: Vec<ContractVerification>,
}

impl ModPolicy {
    /// Test only: a policy holding acceptance records for `contracts`.
    #[cfg(test)]
    pub(crate) fn verifying(contracts: &[ModContract]) -> Self {
        Self {
            verified: contracts
                .iter()
                .map(|c| ContractVerification::of(c, "test"))
                .collect(),
        }
    }

    /// Production: only exact acceptance records.
    pub fn production() -> Self {
        Self {
            verified: verified_contracts(),
        }
    }
}

/// Reviewed mod contracts. A contract joins production only after its
/// revision passed real-runtime acceptance and review; it is available only
/// while an exact record in [`verified_contracts`] matches it.
pub fn reviewed_contracts() -> Vec<ModContract> {
    vec![cnf_v124_contract()]
}

/// SHA-256 of `src-tauri/wrappers/launch-cnf-v124-modded.sh`, the reviewed
/// S3 modded wrapper for CNF v1.2.4-amd. A test keeps the two in step.
pub const CNF_V124_MODDED_WRAPPER_HASH: &str =
    "8fa6296ce2410b11a4e75f8026d533614da0e64e92db424393414322f7d6aa29";

/// The reviewed contract for CNF v1.2.4-amd, revision 3.
fn cnf_v124_contract() -> ModContract {
    let slot = |kind, path: &str| StateSlot {
        kind,
        anchor: StateAnchor::Installation,
        path: format!("cnf-eval/runtime/{path}"),
    };
    ModContract {
        adapter_id: "cnf-v124-amd".into(),
        family: crate::adapters::Family::Cnf,
        release: "1.2.4-amd".into(),
        binary_hash: "57f74952e7c90f97dff19777ba7f798608616a9b52e315d65ded6b84932bd03e".into(),
        reviewed_wrapper_hash: "a592fc2700797efbcae4952aa82939029ce8394feff61593e585883d89acd91f"
            .into(),
        // Revision 2: the modded wrapper runs no host-side helper.
        // Revision 3: the runtime-local inputs below are pinned.
        revision: 3,
        mechanism: ModMechanism::CnfNativePlugins,
        formats: vec!["dll".into(), "asi".into()],
        architecture: "x64",
        load_order: LoadOrder::FileNameBytes,
        asi_hosts: vec![],
        layout: ModLayout::Flat,
        mods_state_dir: None,
        modded: ModdedLaunch {
            wrapper: "cnf-eval/runtime/launch-cnf-v124-modded.sh".into(),
            wrapper_hash: CNF_V124_MODDED_WRAPPER_HASH.into(),
            mount: SandboxMount::CnfAppMods,
            state: ModdedState {
                // The order is part of the wrapper's reviewed slot check.
                slots: vec![
                    slot(StateKind::Saves, "state/data-v124"),
                    slot(StateKind::Cache, "state/cache-v124"),
                    slot(StateKind::ShaderCache, "state/mesa-cache-v124"),
                    slot(StateKind::ShaderCache, "state/vkd3d-cache-v124"),
                    slot(StateKind::WinePrefix, "state/prefix-cachyos"),
                    slot(StateKind::Logs, "state/logs"),
                    slot(StateKind::Config, "home"),
                ],
                wine_prefix: WinePrefix::Isolated,
                profile: "cnf-v124-modded".into(),
            },
        },
        protected_inputs: cnf_v124_protected_inputs(),
        requires_consent: true,
        review: "Revision 3, reviewed and verified: docs/archive/MOD-WRAPPER-REVIEW.md, \
                 docs/archive/v0.8.0-dev.4-m07-acceptance.md and docs/archive/v0.8.0-dev.5-m07-regression.md."
            .into(),
    }
}

/// Every runtime-local input `launch-cnf-v124-modded.sh` binds into the
/// sandbox, except the executable (`binary_hash`). Taken from the reviewed
/// reviewed installation. The shader
/// tree equals the descriptor's `shaderSet` and the FidelityFX files equal
/// the wrapper's own pins. Proton and the host's `/usr` are system trust
/// dependencies, documented in docs/RUNTIME-MOD-CONTRACT.md.
fn cnf_v124_protected_inputs() -> Vec<ProtectedInput> {
    let victory = "victory-xmem-runtime-97c995c/app";
    let sdk = "victory-amd/fidelityfx";
    vec![
        ProtectedInput::tree(
            "cnf-eval/runtime/app-cnf-v124/shader-replace",
            247,
            "38d6babcfc62fd2f4d87e4a90274762159d04d16a714a9e0a7f6a14952d59d8b",
        ),
        ProtectedInput::file(
            &format!("{victory}/d3d12.dll"),
            "bb98f11f37154bc0eb048f9759a88a2e93f6bf4135c7293dad6934a6e55ef390",
        ),
        ProtectedInput::file(
            &format!("{victory}/d3d12core.dll"),
            "117e549b5a67835addcd4d9530928e6b4a96afa1f1d44e74d0bd5249884b3f4a",
        ),
        ProtectedInput::file(
            &format!("{victory}/dxgi.dll"),
            "e3c1178eb7f0dd59f91bcfcc257549e5b9cfdb5e8508719293de7f8704f53160",
        ),
        ProtectedInput::file(
            &format!("{victory}/d3dcompiler_47.dll"),
            "4432bbd1a390874f3f0a503d45cc48d346abc3a8c0213c289f4b615bf0ee84f3",
        ),
        ProtectedInput::tree(
            &format!("{victory}/dxc"),
            2,
            "55bc93f961dafa334b671830b3d96f1ff75ce6ade638ea222889df7dd5f2e012",
        ),
        ProtectedInput::tree(
            "victory-xmem-build-97c995c/deps/mesa-inst",
            5,
            "9cdb4143ea39e008263ca80dc9866d763b974ee8d673e1d92b07ece06e837fc8",
        ),
        ProtectedInput::file(
            &format!("{sdk}/amd_fidelityfx_loader_dx12.dll"),
            "e2191d3c0828be45eb8affd4e3ec0378f2293adc345b772a7170edcf3b021ecb",
        ),
        ProtectedInput::file(
            &format!("{sdk}/amd_fidelityfx_upscaler_dx12.dll"),
            "aad4fccccb29084a655f9a4f9f613bd22c8c03fb4a0f8840148cc6543b4ccace",
        ),
        ProtectedInput::file(
            &format!("{sdk}/amd_fidelityfx_framegeneration_dx12.dll"),
            "e6843252f58b0341a0d80f6a20bc0d840643ee95bc48c22cac08745344577bb6",
        ),
    ]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ModUnavailable {
    /// The contract is for a different (or changed) wrapper.
    WrapperMismatch,
    /// The contract is for a different runtime executable.
    ExecutableMismatch,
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
            Self::ExecutableMismatch => {
                "The mod contract was reviewed for a different runtime build."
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
    /// A reviewed contract with an exact acceptance record.
    Available { contract: Box<ModContract> },
}

impl ModSupport {
    pub fn contract(&self) -> Option<&ModContract> {
        match self {
            Self::Available { contract, .. } => Some(contract),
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
        policy: &ModPolicy,
        contracts: &[ModContract],
    ) -> Self {
        let Some(contract) = contracts.iter().find(|c| c.adapter_id == adapter.id) else {
            // A trusted runtime that declares its own mod loading.
            return match ModContract::declared(adapter) {
                Some(contract) if !source.reviewed() => Self::Available {
                    contract: Box::new(contract),
                },
                _ => Self::Undeclared,
            };
        };
        if !source.reviewed() {
            return Self::unavailable(ModUnavailable::NotReviewed);
        }
        if contract.mechanism == ModMechanism::RuntimeDeclared {
            return Self::unavailable(ModUnavailable::Invalid);
        }
        if contract.reviewed_wrapper_hash != adapter.wrapper_hash {
            return Self::unavailable(ModUnavailable::WrapperMismatch);
        }
        if contract.binary_hash != adapter.binary_hash {
            return Self::unavailable(ModUnavailable::ExecutableMismatch);
        }
        if contract.validate(adapter).is_err() {
            return Self::unavailable(ModUnavailable::Invalid);
        }
        if !policy.verified.iter().any(|v| v.verifies(contract)) {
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
    /// The contract of a runtime whose descriptor declares `"mods"`. Its
    /// modded session runs the runtime's own trusted wrapper with three
    /// launcher-owned folders, for saves, the Wine prefix and settings
    /// (the protocol in docs/RUNTIME-DESCRIPTORS.md). Nothing is pinned
    /// beyond the trust the runtime already has.
    pub fn declared(adapter: &Adapter) -> Option<Self> {
        let mods = adapter.mods.as_ref()?;
        let slot = |kind, path: &str| StateSlot {
            kind,
            anchor: StateAnchor::Installation,
            path: path.into(),
        };
        // A native runtime has no Wine prefix to keep apart.
        let (mut slots, wine_prefix) = if adapter.platform.native() {
            (
                vec![
                    slot(StateKind::Saves, &adapter.save_path),
                    slot(StateKind::Config, "config"),
                ],
                WinePrefix::NotUsed,
            )
        } else {
            (
                vec![
                    slot(StateKind::Saves, &adapter.save_path),
                    slot(StateKind::WinePrefix, "prefix"),
                    slot(StateKind::Config, "config"),
                ],
                WinePrefix::Isolated,
            )
        };
        if let Some(dir) = &mods.state_dir {
            slots.push(StateSlot {
                kind: StateKind::ModData,
                anchor: StateAnchor::Mods,
                path: dir.clone(),
            });
        }
        Some(Self {
            adapter_id: adapter.id.clone(),
            family: adapter.family,
            release: adapter
                .release
                .clone()
                .unwrap_or_else(|| adapter.revision.clone()),
            binary_hash: String::new(),
            reviewed_wrapper_hash: String::new(),
            revision: 1,
            mechanism: ModMechanism::RuntimeDeclared,
            formats: mods.formats.clone(),
            architecture: "x64",
            load_order: LoadOrder::FileNameBytes,
            asi_hosts: mods.asi_hosts.clone(),
            layout: ModLayout::for_formats(&mods.formats),
            mods_state_dir: mods.state_dir.clone(),
            modded: ModdedLaunch {
                wrapper: adapter.wrapper.clone(),
                wrapper_hash: adapter.wrapper_hash.clone(),
                mount: SandboxMount::RuntimeDefined,
                state: ModdedState {
                    slots,
                    wine_prefix,
                    profile: format!("{}-modded", adapter.profile),
                },
            },
            protected_inputs: vec![],
            requires_consent: true,
            review:
                "Declared by the runtime's descriptor, which you trusted; not reviewed by Pierhead."
                    .into(),
        })
    }

    /// `<adapter>@<revision>`, the name an acceptance record uses.
    #[cfg(test)]
    pub fn key(&self) -> String {
        format!("{}@{}", self.adapter_id, self.revision)
    }

    /// Safety rules every reviewed contract must meet.
    pub fn validate(&self, adapter: &Adapter) -> Result<(), String> {
        let modded = &self.modded;
        if self.revision == 0 || !is_sha256(&self.binary_hash) {
            return Err("A contract names its revision and runtime executable digest".into());
        }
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
        let mut seen = std::collections::HashSet::new();
        for input in &self.protected_inputs {
            let shape = match input.kind {
                InputKind::File => input.files == 1,
                InputKind::Tree => input.files >= 1,
            };
            if !safe_relative(&input.path)
                || !is_sha256(&input.digest)
                || !shape
                || !seen.insert(input.path.as_str())
            {
                return Err(
                    "Protected runtime inputs must be pinned, distinct relative paths".into(),
                );
            }
        }
        modded.state.validate(adapter)
    }
}

/// What mod management contributes to one launch. Built under the engine
/// mutex at spawn time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModLaunch {
    Vanilla,
    Modded {
        installation: InstallationId,
        /// The mod profile this deployment belongs to; it selects the
        /// separate modded state.
        profile: String,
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
    /// Brings the deployment of the profile modded Play uses up to date.
    /// Runs under the operation lease, before [`Self::for_launch`]; an error
    /// stops the modded launch.
    fn prepare(
        &self,
        _installation: &InstallationId,
        _contract: &ModContract,
        _now: u64,
        _cancel: &CancelToken,
    ) -> Result<(), String> {
        Ok(())
    }

    fn for_launch(&self, installation: &InstallationId) -> Result<ModLaunch, String>;

    /// For a runtime that loads mods itself: the mod profile's lasting folder
    /// with the mods of `launch`, which the session may write in. Runs under
    /// the operation lease.
    fn folder(
        &self,
        _launch: &ModLaunch,
        _contract: &ModContract,
        _state_root: &Path,
    ) -> Result<Option<PathBuf>, String> {
        Ok(None)
    }

    /// What `launch` loads, to keep with the session.
    fn loaded(&self, _launch: &ModLaunch) -> Option<LoadedMods> {
        None
    }
}

/// The mods of one session, as its history keeps them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoadedMods {
    pub installation: String,
    pub profile: String,
    pub mods: Vec<LoadedMod>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoadedMod {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub version: Option<String>,
    pub digest: String,
}

/// A modded launch that passed every check. Only this type may reach the
/// session builder, which runs the contract's reviewed modded wrapper with
/// [`AuthorizedModLaunch::environment`] and nothing else from mod management.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuthorizedModLaunch {
    pub source: PathBuf,
    /// `storage::tree_digest` of `source` when it was authorized. The session
    /// builder checks it again right before spawning.
    pub digest: String,
    pub mount: SandboxMount,
    pub wrapper: String,
    pub wrapper_hash: String,
    /// The runtime executable the contract was reviewed for. The session
    /// builder starts a modded session only with exactly these bytes.
    pub binary_hash: String,
    /// The contract's protected runtime inputs. The session builder checks
    /// every one right before spawning.
    pub protected_inputs: Vec<ProtectedInput>,
    pub state: ModdedState,
    /// `<data>/mod-state/<installation>/<mod profile>`, checked to be free
    /// of links. Every binding source is below it.
    pub state_root: PathBuf,
    pub bindings: Vec<StateBinding>,
    /// Save-backup profile for this mod profile's saves.
    pub backup_profile: String,
    /// The runtime declared its own mod loading: the session runs the
    /// runtime's trusted wrapper, not a reviewed modded wrapper, and the
    /// executable follows the runtime's own trust.
    pub declared: bool,
    /// See [`LaunchContribution::folder`].
    pub folder: Option<PathBuf>,
    /// See [`LaunchContribution::loaded`].
    pub loaded: Option<LoadedMods>,
}

impl StateAnchor {
    pub fn name(self) -> &'static str {
        match self {
            Self::Installation => "installation",
            Self::Home => "home",
            Self::Mods => "mods",
        }
    }
}

impl AuthorizedModLaunch {
    /// The complete launcher-to-wrapper protocol for a modded session. The
    /// names are fixed here and every value comes from the reviewed contract
    /// or from launcher-owned directories, never from a mod or a profile
    /// document:
    ///
    /// - `VI_SESSION=modded`
    /// - `VI_MOD_DEPLOYMENT`: the verified deployment, to bind read-only at
    /// - `VI_MOD_MOUNT`: the contract's fixed sandbox mount (reviewed
    ///   contracts only)
    /// - `VI_MOD_FOLDER`: the same mods in a lasting folder the session may
    ///   write in (runtimes that load Windows mods themselves only)
    /// - `VI_MOD_WINE_PREFIX`: `isolated` or `not-used`
    /// - `VI_MOD_STATE_COUNT` and, for each slot `i`, `VI_MOD_STATE_<i>_KIND`,
    ///   `_ANCHOR` (`installation`, `home` or `mods`), `_PATH` (relative to the
    ///   anchor) and `_SOURCE` (the launcher-owned directory to bind there).
    ///
    /// The reviewed modded wrapper must bind every slot and must not mount
    /// the vanilla locations.
    pub fn environment(&self) -> Vec<(String, std::ffi::OsString)> {
        let mut env: Vec<(String, std::ffi::OsString)> = vec![
            ("VI_SESSION".into(), "modded".into()),
            ("VI_MOD_DEPLOYMENT".into(), self.source.clone().into()),
            (
                "VI_MOD_WINE_PREFIX".into(),
                match self.state.wine_prefix {
                    WinePrefix::Isolated => "isolated",
                    WinePrefix::NotUsed => "not-used",
                }
                .into(),
            ),
            (
                "VI_MOD_STATE_COUNT".into(),
                self.bindings.len().to_string().into(),
            ),
        ];
        // A declaring runtime places the mods itself: no sandbox mount.
        if !self.mount.path().is_empty() {
            env.insert(2, ("VI_MOD_MOUNT".into(), self.mount.path().into()));
        }
        if let Some(folder) = &self.folder {
            env.push(("VI_MOD_FOLDER".into(), folder.clone().into()));
        }
        for (index, binding) in self.bindings.iter().enumerate() {
            let key = |field: &str| format!("VI_MOD_STATE_{index}_{field}");
            env.push((key("KIND"), binding.slot.kind.name().into()));
            env.push((key("ANCHOR"), binding.slot.anchor.name().into()));
            env.push((key("PATH"), binding.slot.path.clone().into()));
            env.push((key("SOURCE"), binding.source.clone().into()));
        }
        env
    }

    /// The launcher-owned directory bound at the contract's `Saves` slot.
    pub fn saves(&self) -> Option<&Path> {
        self.bindings
            .iter()
            .find(|binding| binding.slot.kind == StateKind::Saves)
            .map(|binding| binding.source.as_path())
    }
}

pub const MODDED_LAUNCH_UNAVAILABLE: &str =
    "Modded sessions are not available for this runtime. Vanilla play is unaffected.";

impl ModLaunch {
    /// Checks a modded launch against the installation's mod support, the
    /// deployment root (`<data>/mods/deploy`) and the modded state root
    /// (`<data>/mod-state`). Vanilla always passes.
    pub fn authorize(
        &self,
        installation: &InstallationId,
        support: &ModSupport,
        deploy_root: &Path,
        state_base: &Path,
    ) -> Result<Option<AuthorizedModLaunch>, String> {
        let Self::Modded {
            installation: target,
            profile,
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
        let actual = crate::known::tree(&resolved).map_err(|e| e.to_string())?;
        if &actual != digest {
            return Err("The mod deployment changed after it was prepared. Press Play again to prepare it once more.".into());
        }
        let state = &contract.modded.state;
        let backup_profile = state.backup_profile(profile)?;
        // The state root may not exist yet; any part that does must be a real
        // directory, never a link.
        let state_root = crate::archive::resolve_below(
            state_base,
            &format!("{}/{profile}", installation.as_str()),
        )?;
        if std::fs::symlink_metadata(&state_root).is_ok_and(|m| !m.is_dir()) {
            return Err("The modded state folder is not a directory".into());
        }
        Ok(Some(AuthorizedModLaunch {
            source: resolved,
            digest: actual,
            mount: contract.modded.mount,
            wrapper: contract.modded.wrapper.clone(),
            wrapper_hash: contract.modded.wrapper_hash.clone(),
            binary_hash: contract.binary_hash.clone(),
            protected_inputs: contract.protected_inputs.clone(),
            bindings: state.bindings(&state_root),
            state: state.clone(),
            state_root,
            backup_profile,
            declared: contract.mechanism == ModMechanism::RuntimeDeclared,
            folder: None,
            loaded: None,
        }))
    }
}

/// Lifecycle changes that affect an installation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallationChange {
    /// A different installation of the runtime became active. Each
    /// installation keeps its own state; nothing moves between them.
    Activate,
    /// A detached installation was re-attached at a new root under its
    /// original identity. `executable_identical` is true only when the new
    /// executable matches a digest recorded for this installation (its
    /// acceptance or, without one, the reviewed pin). Unknown is `false`, so
    /// consent tied to an executable never carries over silently.
    Relocate { executable_identical: bool },
    /// The record of a detached installation was removed at the user's
    /// request. Its backups stay without an owner; no file changes.
    Forget,
    /// The user removed or deleted the runtime itself, and was told that what
    /// is kept for it goes too. Saves and backups stay without an owner.
    Remove,
}

/// Implemented by mod management; called by the lifecycle under the
/// operation lease, after the session check and before any file or record
/// changes. `before_change` may refuse and the operation then changes
/// nothing. It is called for `Activate`, `Forget` and `Remove`; relocation is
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

    fn adapter() -> Adapter {
        roster(false)
            .into_iter()
            .find(|a| a.id == "cnf-v124-amd")
            .unwrap()
    }

    /// Shadows every vanilla state path plus a home-anchored Wine prefix and
    /// configuration, the way a reviewed modded wrapper would have to.
    fn synthetic_state(adapter: &Adapter) -> ModdedState {
        let mut slots: Vec<StateSlot> = PathPolicy::of(adapter)
            .state
            .into_iter()
            .map(|path| StateSlot {
                kind: if path == adapter.save_path {
                    StateKind::Saves
                } else if path == adapter.cache_root {
                    StateKind::Cache
                } else {
                    StateKind::Other
                },
                anchor: StateAnchor::Installation,
                path,
            })
            .collect();
        slots.push(StateSlot {
            kind: StateKind::WinePrefix,
            anchor: StateAnchor::Home,
            path: ".local/share/cnf/prefix".into(),
        });
        slots.push(StateSlot {
            kind: StateKind::Config,
            anchor: StateAnchor::Home,
            path: ".config/cnf".into(),
        });
        slots.push(StateSlot {
            kind: StateKind::ShaderCache,
            anchor: StateAnchor::Home,
            path: ".cache/cnf-shaders".into(),
        });
        ModdedState {
            slots,
            wine_prefix: WinePrefix::Isolated,
            profile: "cnf-v124-modded".into(),
        }
    }

    /// A synthetic contract shaped like the S3 request. Not registered.
    pub(crate) fn synthetic(adapter: &Adapter) -> ModContract {
        ModContract {
            adapter_id: adapter.id.clone(),
            family: adapter.family,
            release: adapter.release.clone().unwrap(),
            binary_hash: adapter.binary_hash.clone(),
            reviewed_wrapper_hash: adapter.wrapper_hash.clone(),
            revision: 1,
            mechanism: ModMechanism::CnfNativePlugins,
            formats: vec!["dll".into(), "asi".into()],
            architecture: "x64",
            load_order: LoadOrder::FileNameBytes,
            asi_hosts: vec![],
            layout: ModLayout::Flat,
            mods_state_dir: None,
            modded: ModdedLaunch {
                wrapper: "cnf-eval/runtime/launch-cnf-v124-modded.sh".into(),
                wrapper_hash: "0".repeat(64),
                mount: SandboxMount::CnfAppMods,
                state: synthetic_state(adapter),
            },
            protected_inputs: vec![],
            requires_consent: true,
            review: "synthetic test contract".into(),
        }
    }

    /// The owner-approved record, field by field. Changing it, or adding a
    /// second one, must fail here first.
    fn approved_record() -> ContractVerification {
        ContractVerification {
            adapter_id: "cnf-v124-amd".into(),
            release: "1.2.4-amd".into(),
            binary_hash: "57f74952e7c90f97dff19777ba7f798608616a9b52e315d65ded6b84932bd03e".into(),
            wrapper_hash: "a592fc2700797efbcae4952aa82939029ce8394feff61593e585883d89acd91f".into(),
            modded_wrapper_hash: "8fa6296ce2410b11a4e75f8026d533614da0e64e92db424393414322f7d6aa29"
                .into(),
            protected_inputs: "fcbb6f41183f3eeba88d8de39a729933406f9bb8d56e6240f40f54b71b7c4f42"
                .into(),
            revision: 3,
            acceptance: "docs/archive/v0.8.0-dev.4-m07-acceptance.md, docs/archive/v0.8.0-dev.5-m07-regression.md"
                .into(),
        }
    }

    #[test]
    fn only_the_approved_contract_is_verified() {
        assert_eq!(verified_contracts(), vec![approved_record()]);
        let reviewed = reviewed_contracts();
        assert_eq!(reviewed.len(), 1);
        assert_eq!(reviewed[0].key(), "cnf-v124-amd@3");
        assert!(approved_record().verifies(&reviewed[0]));
        // In production exactly cnf-v124-amd has mod support; every other
        // bundled runtime declares none.
        for adapter in roster(true) {
            let support = ModSupport::derive(
                ContractSource::Reviewed,
                &adapter,
                &ModPolicy::production(),
                &reviewed_contracts(),
            );
            if adapter.id == "cnf-v124-amd" {
                assert_eq!(
                    support,
                    ModSupport::Available {
                        contract: Box::new(reviewed[0].clone()),
                    }
                );
            } else {
                assert_eq!(support, ModSupport::Undeclared, "{}", adapter.id);
            }
        }
        // The record covers exactly this contract: any other revision,
        // executable, wrapper or protected input is not verified.
        let contract = &reviewed[0];
        let mut changes = vec![];
        let mut changed = contract.clone();
        changed.revision = 4;
        changes.push(changed);
        let mut changed = contract.clone();
        changed.binary_hash = "e".repeat(64);
        changes.push(changed);
        let mut changed = contract.clone();
        changed.modded.wrapper_hash = "1".repeat(64);
        changes.push(changed);
        let mut changed = contract.clone();
        changed.protected_inputs[6].digest = "2".repeat(64);
        changes.push(changed);
        let mut changed = contract.clone();
        changed.protected_inputs.pop();
        changes.push(changed);
        for changed in changes {
            assert!(!approved_record().verifies(&changed));
            assert!(matches!(
                ModSupport::derive(
                    ContractSource::Reviewed,
                    &adapter(),
                    &ModPolicy::production(),
                    &[changed],
                ),
                ModSupport::Unavailable { .. }
            ));
        }
        // A changed runtime is refused before the record is consulted, and
        // descriptor sources never gain the contract.
        let mut rebuilt = adapter();
        rebuilt.binary_hash = "e".repeat(64);
        assert!(matches!(
            ModSupport::derive(
                ContractSource::Reviewed,
                &rebuilt,
                &ModPolicy::production(),
                &reviewed
            ),
            ModSupport::Unavailable {
                why: ModUnavailable::ExecutableMismatch,
                ..
            }
        ));
        for source in [ContractSource::Imported, ContractSource::UserSupplied] {
            assert!(
                ModSupport::derive(source, &adapter(), &ModPolicy::production(), &reviewed)
                    .contract()
                    .is_none()
            );
        }
    }

    /// A declaration is the trusted runtime's own: a reviewed runtime never
    /// gets mod support from it, a reviewed contract always wins, and the
    /// declared contract keeps modded state in launcher-owned folders.
    #[test]
    fn only_a_trusted_runtime_can_declare_its_own_mod_loading() {
        let mut declaring = adapter();
        declaring.id = "larpcity".into();
        declaring.mods = Some(crate::adapters::DeclaredMods {
            formats: vec!["dll".into()],
            asi_hosts: vec![],
            state_dir: None,
        });
        let production = ModPolicy::production();
        let derive = |source, adapter: &Adapter, contracts: &[ModContract]| {
            ModSupport::derive(source, adapter, &production, contracts)
        };
        for source in [ContractSource::Imported, ContractSource::UserSupplied] {
            let support = derive(source, &declaring, &[]);
            let contract = support.contract().expect("declared support");
            assert_eq!(contract.mechanism, ModMechanism::RuntimeDeclared);
            assert_eq!(contract.formats, ["dll"]);
            assert_eq!(contract.modded.wrapper, declaring.wrapper);
            assert_eq!(contract.modded.mount.path(), "");
            let state = &contract.modded.state;
            assert_eq!(state.profile, format!("{}-modded", declaring.profile));
            let kinds: Vec<_> = state.slots.iter().map(|slot| slot.kind).collect();
            assert_eq!(
                kinds,
                [StateKind::Saves, StateKind::WinePrefix, StateKind::Config]
            );
            assert!(contract.requires_consent);
            // Without a declaration there is nothing to load mods.
            let mut silent = declaring.clone();
            silent.mods = None;
            assert_eq!(derive(source, &silent, &[]), ModSupport::Undeclared);
        }
        assert_eq!(
            derive(ContractSource::Reviewed, &declaring, &[]),
            ModSupport::Undeclared
        );
        // A declared contract can never pass as a reviewed one.
        let declared = ModContract::declared(&declaring).unwrap();
        assert!(matches!(
            derive(ContractSource::Reviewed, &declaring, &[declared]),
            ModSupport::Unavailable {
                why: ModUnavailable::Invalid,
                ..
            }
        ));
        // A reviewed contract for the ID decides, whatever is declared.
        let mut reviewed_id = declaring.clone();
        reviewed_id.id = adapter().id;
        assert!(matches!(
            derive(
                ContractSource::UserSupplied,
                &reviewed_id,
                &reviewed_contracts()
            ),
            ModSupport::Unavailable {
                why: ModUnavailable::NotReviewed,
                ..
            }
        ));
    }

    #[test]
    fn a_contract_needs_review_a_matching_wrapper_and_verification() {
        let adapter = adapter();
        let contracts = [synthetic(&adapter)];
        let verified = &ModPolicy::verifying(&contracts);
        let derive = |source, policy| ModSupport::derive(source, &adapter, policy, &contracts);
        assert!(
            derive(ContractSource::Reviewed, verified)
                .contract()
                .is_some()
        );
        for source in [ContractSource::Imported, ContractSource::UserSupplied] {
            assert!(matches!(
                derive(source, verified),
                ModSupport::Unavailable {
                    why: ModUnavailable::NotReviewed,
                    ..
                }
            ));
        }
        assert!(matches!(
            derive(ContractSource::Reviewed, &ModPolicy::production()),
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
    fn the_modded_wrapper_file_is_the_pinned_one() {
        use sha2::Digest;
        let bytes = include_bytes!("../wrappers/launch-cnf-v124-modded.sh");
        assert_eq!(
            format!("{:x}", sha2::Sha256::digest(bytes)),
            CNF_V124_MODDED_WRAPPER_HASH
        );
    }

    #[test]
    fn the_modded_wrapper_starts_no_host_helper() {
        let text = include_str!("../wrappers/launch-cnf-v124-modded.sh");
        let code: Vec<&str> = text
            .lines()
            .map(str::trim)
            .filter(|line| !line.starts_with('#'))
            .collect();
        for name in [
            "cnf-mem-watchdog",
            "cnf-telemetry",
            "CNF_WATCHDOG",
            "CNF_TELEMETRY",
            "python",
        ] {
            assert!(
                !code.iter().any(|line| line.contains(name)),
                "{name} in the modded wrapper"
            );
        }
        // No background job: the sandbox is the launcher's foreground child.
        assert!(
            !code
                .iter()
                .any(|line| line.ends_with('&') && !line.ends_with("&&"))
        );
        assert_eq!(
            code.iter()
                .filter(|line| line.starts_with("exec \"${cmd[@]}\""))
                .count(),
            1
        );
        assert_eq!(
            code.iter().rev().find(|line| !line.is_empty()),
            Some(&"run_bwrap")
        );
    }

    #[test]
    fn reviewed_contracts_match_their_runtime() {
        let contracts = reviewed_contracts();
        assert!(!contracts.is_empty());
        for contract in contracts {
            let adapter = roster(false)
                .into_iter()
                .find(|a| a.id == contract.adapter_id)
                .unwrap();
            assert_eq!(Some(&contract.release), adapter.release.as_ref());
            assert_eq!(contract.binary_hash, adapter.binary_hash);
            assert_eq!(contract.reviewed_wrapper_hash, adapter.wrapper_hash);
            assert_eq!(contract.family, adapter.family);
            assert!(contract.revision >= 1);
            assert!(contract.requires_consent);
            contract.validate(&adapter).unwrap();
        }
    }

    /// The pinned list agrees with the two pins the launcher already had: the
    /// descriptor's reviewed shader set and the wrapper's FidelityFX checks.
    #[test]
    fn the_contract_protects_every_runtime_input_its_wrapper_binds() {
        let adapter = adapter();
        let contract = reviewed_contracts().remove(0);
        let inputs = &contract.protected_inputs;
        let set = adapter.shader_set.as_ref().unwrap();
        assert!(inputs.contains(&ProtectedInput::tree(&set.path, set.files, &set.digest)));
        let wrapper = include_str!("../wrappers/launch-cnf-v124-modded.sh");
        let fidelityfx: Vec<_> = inputs
            .iter()
            .filter(|input| input.path.starts_with("victory-amd/fidelityfx/"))
            .collect();
        assert_eq!(fidelityfx.len(), 3);
        for input in fidelityfx {
            let name = input.path.rsplit('/').next().unwrap();
            assert!(
                wrapper.contains(&format!("{}  {name}", input.digest)),
                "{name}"
            );
        }
        // Every bind source below the installation besides the executable,
        // the generated etc files and the game directory is protected.
        for bound in [
            "$base/app-cnf-v124/shader-replace",
            "$pinned_victory/app/d3d12.dll",
            "$pinned_victory/app/d3d12core.dll",
            "$pinned_victory/app/dxgi.dll",
            "$pinned_victory/app/d3dcompiler_47.dll",
            "$pinned_victory/app/dxc",
            "$sdk/amd_fidelityfx_loader_dx12.dll",
            "$sdk/amd_fidelityfx_upscaler_dx12.dll",
            "$sdk/amd_fidelityfx_framegeneration_dx12.dll",
            "$mesa_inst",
        ] {
            assert!(
                wrapper.contains(&format!("--ro-bind \"{bound}\"")),
                "{bound}"
            );
        }
        assert_eq!(inputs.len(), 10);
        // The digest the proposed verification record for revision 3 names
        // (docs/archive/v0.8.0-dev.5-m07-regression.md).
        assert_eq!(
            protected_inputs_digest(inputs),
            "fcbb6f41183f3eeba88d8de39a729933406f9bb8d56e6240f40f54b71b7c4f42"
        );
    }

    #[test]
    fn protected_inputs_must_be_pinned_distinct_relative_paths() {
        let adapter = adapter();
        let good = ProtectedInput::file("dir/a.dll", &"a".repeat(64));
        let bad = [
            vec![ProtectedInput::file("/abs/a.dll", &"a".repeat(64))],
            vec![ProtectedInput::file("../a.dll", &"a".repeat(64))],
            vec![ProtectedInput::file("dir/a.dll", "short")],
            vec![ProtectedInput::tree("dir/t", 0, &"a".repeat(64))],
            vec![ProtectedInput {
                files: 2,
                ..good.clone()
            }],
            vec![good.clone(), good.clone()],
        ];
        for inputs in bad {
            let mut contract = synthetic(&adapter);
            contract.protected_inputs = inputs;
            assert!(contract.validate(&adapter).is_err());
        }
        let mut contract = synthetic(&adapter);
        contract.protected_inputs = vec![good];
        contract.validate(&adapter).unwrap();
    }

    #[test]
    fn a_protected_input_fails_closed_when_missing_changed_added_or_linked() {
        use std::fs;
        let root = tempfile::tempdir().unwrap();
        let base = root.path();
        fs::create_dir_all(base.join("app/dxc")).unwrap();
        fs::write(base.join("app/d3d12.dll"), b"reviewed").unwrap();
        fs::write(base.join("app/dxc/dxil.dll"), b"one").unwrap();
        fs::write(base.join("app/dxc/dxcompiler.dll"), b"two").unwrap();
        let file = ProtectedInput::file(
            "app/d3d12.dll",
            &crate::adapters::hash_file(&base.join("app/d3d12.dll")).unwrap(),
        );
        let (files, digest) = crate::adapters::shader_digest(&base.join("app/dxc")).unwrap();
        let tree = ProtectedInput::tree("app/dxc", files, &digest);
        file.verify(base).unwrap();
        tree.verify(base).unwrap();

        fs::write(base.join("app/d3d12.dll"), b"reviewee").unwrap();
        let error = file.verify(base).unwrap_err();
        assert!(error.contains("app/d3d12.dll"), "{error}");
        fs::write(base.join("app/d3d12.dll"), b"reviewed").unwrap();

        fs::write(base.join("app/dxc/extra.dll"), b"").unwrap();
        assert!(tree.verify(base).is_err());
        fs::remove_file(base.join("app/dxc/extra.dll")).unwrap();
        fs::write(base.join("app/dxc/dxil.dll"), b"One").unwrap();
        assert!(tree.verify(base).is_err());
        fs::write(base.join("app/dxc/dxil.dll"), b"one").unwrap();
        tree.verify(base).unwrap();

        // A link to identical bytes is refused, for the file and on the path.
        fs::write(base.join("elsewhere.dll"), b"reviewed").unwrap();
        fs::rename(base.join("app/d3d12.dll"), base.join("moved.dll")).unwrap();
        std::os::unix::fs::symlink(base.join("elsewhere.dll"), base.join("app/d3d12.dll")).unwrap();
        assert!(file.verify(base).is_err());
        fs::remove_file(base.join("app/d3d12.dll")).unwrap();
        assert!(file.verify(base).is_err(), "missing");
        fs::rename(base.join("moved.dll"), base.join("app/d3d12.dll")).unwrap();
        fs::rename(base.join("app"), base.join("real")).unwrap();
        std::os::unix::fs::symlink(base.join("real"), base.join("app")).unwrap();
        assert!(file.verify(base).is_err());
        assert!(tree.verify(base).is_err());
    }

    #[test]
    fn a_verification_record_must_match_every_bound_field() {
        let adapter = adapter();
        let contract = synthetic(&adapter);
        let record = ContractVerification::of(&contract, "acceptance record");
        assert!(record.verifies(&contract));
        let mut changes: Vec<ModContract> = Vec::new();
        let mut changed = contract.clone();
        changed.revision = 2;
        changes.push(changed);
        let mut changed = contract.clone();
        changed.modded.wrapper_hash = "1".repeat(64);
        changes.push(changed);
        let mut changed = contract.clone();
        changed.binary_hash = "2".repeat(64);
        changes.push(changed);
        let mut changed = contract.clone();
        changed.reviewed_wrapper_hash = "3".repeat(64);
        changes.push(changed);
        let mut changed = contract.clone();
        changed.release = "1.2.5-amd".into();
        changes.push(changed);
        let mut changed = contract.clone();
        changed.adapter_id = "cnf-v125-amd".into();
        changes.push(changed);
        // The protected inputs are bound too: one more, one changed, or the
        // same ones in another order.
        let mut pinned = contract.clone();
        pinned.protected_inputs = vec![
            ProtectedInput::file("a/one.dll", &"a".repeat(64)),
            ProtectedInput::tree("a/tree", 2, &"b".repeat(64)),
        ];
        let pinned_record = ContractVerification::of(&pinned, "acceptance record");
        assert!(pinned_record.verifies(&pinned));
        assert!(!record.verifies(&pinned));
        assert!(!pinned_record.verifies(&contract));
        let mut changed = pinned.clone();
        changed.protected_inputs[1].digest = "c".repeat(64);
        assert!(!pinned_record.verifies(&changed));
        let mut changed = pinned.clone();
        changed.protected_inputs[1].files = 3;
        assert!(!pinned_record.verifies(&changed));
        let mut changed = pinned.clone();
        changed.protected_inputs.reverse();
        assert!(!pinned_record.verifies(&changed));
        for changed in changes {
            assert!(!record.verifies(&changed));
        }
        // A contract without a revision or executable digest is not valid.
        let mut unbound = contract.clone();
        unbound.revision = 0;
        assert!(unbound.validate(&adapter).is_err());
        let mut unbound = contract;
        unbound.binary_hash = String::new();
        assert!(unbound.validate(&adapter).is_err());
    }

    #[test]
    fn contracts_must_separate_modded_state_and_keep_consent() {
        let adapter = adapter();
        assert!(synthetic(&adapter).validate(&adapter).is_ok());
        // Leaving any vanilla state path unshadowed would share it.
        let mut uncovered = synthetic(&adapter);
        uncovered
            .modded
            .state
            .slots
            .retain(|slot| slot.kind != StateKind::Cache);
        assert!(
            uncovered
                .validate(&adapter)
                .unwrap_err()
                .contains("does not cover")
        );
        let mut protected = synthetic(&adapter);
        protected.modded.state.slots.push(StateSlot {
            kind: StateKind::Other,
            anchor: StateAnchor::Installation,
            path: adapter.binary.clone(),
        });
        assert!(protected.validate(&adapter).is_err());
        // The Wine prefix is declared either way, never left out.
        let mut silent = synthetic(&adapter);
        silent
            .modded
            .state
            .slots
            .retain(|slot| slot.kind != StateKind::WinePrefix);
        assert!(
            silent
                .validate(&adapter)
                .unwrap_err()
                .contains("Wine prefix")
        );
        silent.modded.state.wine_prefix = WinePrefix::NotUsed;
        assert!(silent.validate(&adapter).is_ok());
        let mut claimed = synthetic(&adapter);
        claimed.modded.state.wine_prefix = WinePrefix::NotUsed;
        assert!(claimed.validate(&adapter).is_err());
        // Nested or escaping locations are refused.
        let mut nested = synthetic(&adapter);
        nested.modded.state.slots.push(StateSlot {
            kind: StateKind::Logs,
            anchor: StateAnchor::Home,
            path: ".config/cnf/logs".into(),
        });
        assert!(nested.validate(&adapter).unwrap_err().contains("overlaps"));
        let mut escaping = synthetic(&adapter);
        escaping.modded.state.slots.push(StateSlot {
            kind: StateKind::Logs,
            anchor: StateAnchor::Home,
            path: "../elsewhere".into(),
        });
        assert!(escaping.validate(&adapter).is_err());
        let mut two_saves = synthetic(&adapter);
        two_saves.modded.state.slots.push(StateSlot {
            kind: StateKind::Saves,
            anchor: StateAnchor::Home,
            path: "saves".into(),
        });
        assert!(two_saves.validate(&adapter).is_err());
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
        struct RefuseForget;
        impl InstallationEvents for RefuseForget {
            fn before_change(
                &self,
                _: &InstallationId,
                change: InstallationChange,
            ) -> Result<(), String> {
                if change == InstallationChange::Forget {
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
        let events: &dyn InstallationEvents = &RefuseForget;
        assert!(
            events
                .before_change(&id, InstallationChange::Forget)
                .is_err()
        );
        assert!(
            events
                .before_change(&id, InstallationChange::Activate)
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

    /// A native Linux runtime's declared contract has no Wine prefix and,
    /// when the descriptor names one, a slot for the loader's state folder
    /// inside the mods folder. A Windows runtime's protocol is unchanged.
    #[test]
    fn a_native_runtime_declares_no_wine_prefix_and_its_loader_state() {
        let mut native = adapter();
        native.id = "cnf-stable-4".into();
        native.platform = crate::adapters::Platform::NativeLinux;
        native.save_path = "state/data/PengVIn/saves".into();
        native.mods =
            Some(serde_json::from_str(r#"{"formats":["so"],"stateDir":".pengvin"}"#).unwrap());
        let contract = ModContract::declared(&native).unwrap();
        assert_eq!(contract.layout, ModLayout::Packages);
        assert_eq!(contract.mods_state_dir.as_deref(), Some(".pengvin"));
        let state = &contract.modded.state;
        assert_eq!(state.wine_prefix, WinePrefix::NotUsed);
        let slots: Vec<(StateKind, StateAnchor, &str)> = state
            .slots
            .iter()
            .map(|slot| (slot.kind, slot.anchor, slot.path.as_str()))
            .collect();
        assert_eq!(
            slots,
            [
                (
                    StateKind::Saves,
                    StateAnchor::Installation,
                    "state/data/PengVIn/saves"
                ),
                (StateKind::Config, StateAnchor::Installation, "config"),
                (StateKind::ModData, StateAnchor::Mods, ".pengvin"),
            ]
        );

        let temp = tempfile::tempdir().unwrap();
        let deploy_root = temp.path().join("mods/deploy");
        let generation = deploy_root.join("g000001");
        std::fs::create_dir_all(generation.join(".pengvin")).unwrap();
        let installation = InstallationId::derive(&native.id, Path::new("/srv/stable-4"));
        let launch = ModLaunch::Modded {
            installation: installation.clone(),
            profile: "default".into(),
            digest: crate::storage::tree_digest(&generation).unwrap(),
            deployment: generation,
            consented: true,
        };
        let support = ModSupport::Available {
            contract: Box::new(contract),
        };
        let authorized = launch
            .authorize(
                &installation,
                &support,
                &deploy_root,
                &temp.path().join("mod-state"),
            )
            .unwrap()
            .unwrap();
        let env: std::collections::BTreeMap<String, String> = authorized
            .environment()
            .into_iter()
            .map(|(key, value)| (key, value.into_string().unwrap()))
            .collect();
        assert_eq!(env["VI_MOD_WINE_PREFIX"], "not-used");
        assert_eq!(env["VI_MOD_STATE_COUNT"], "3");
        assert_eq!(env["VI_MOD_STATE_2_KIND"], "mod-data");
        assert_eq!(env["VI_MOD_STATE_2_ANCHOR"], "mods");
        assert_eq!(env["VI_MOD_STATE_2_PATH"], ".pengvin");
        assert!(env["VI_MOD_STATE_2_SOURCE"].ends_with("/default/02-mod-data"));
        assert!(env["VI_MOD_STATE_0_SOURCE"].ends_with("/default/00-saves"));
        assert!(!env.contains_key("VI_MOD_MOUNT"));

        // The Windows protocol stays as it was: saves, Wine prefix, config.
        let mut windows = adapter();
        windows.mods = Some(serde_json::from_str(r#"{"formats":["dll"]}"#).unwrap());
        let contract = ModContract::declared(&windows).unwrap();
        assert_eq!(contract.layout, ModLayout::Flat);
        let kinds: Vec<StateKind> = contract.modded.state.slots.iter().map(|s| s.kind).collect();
        assert_eq!(
            kinds,
            [StateKind::Saves, StateKind::WinePrefix, StateKind::Config]
        );
        assert_eq!(contract.modded.state.wine_prefix, WinePrefix::Isolated);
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
        let installation = InstallationId::derive(&adapter.id, Path::new("/srv/runtime"));
        let support = ModSupport::Available {
            contract: Box::new(synthetic(&adapter)),
        };
        let state_base = temp.path().join("mod-state");
        let launch = |deployment: PathBuf, digest: &str, consented| ModLaunch::Modded {
            installation: installation.clone(),
            profile: "default".into(),
            deployment,
            digest: digest.into(),
            consented,
        };
        assert_eq!(
            ModLaunch::Vanilla.authorize(
                &installation,
                &ModSupport::Undeclared,
                &deploy_root,
                &state_base
            ),
            Ok(None)
        );
        let ok = launch(generation.clone(), &digest, true)
            .authorize(&installation, &support, &deploy_root, &state_base)
            .unwrap()
            .unwrap();
        assert_eq!(ok.mount.path(), "/app-cnf/mods");
        assert_eq!(ok.backup_profile, "cnf-v124-modded-default");
        assert_eq!(
            ok.state_root,
            state_base.join(installation.as_str()).join("default")
        );
        // Every slot, including the Wine prefix, gets its own folder there.
        assert_eq!(ok.bindings.len(), ok.state.slots.len());
        assert!(
            ok.bindings
                .iter()
                .all(|b| b.source.starts_with(&ok.state_root))
        );
        assert!(ok.bindings.iter().any(|b| {
            b.slot.kind == StateKind::WinePrefix
                && b.source
                    .ends_with(format!("{:02}-wine-prefix", ok.state.slots.len() - 3))
        }));
        // A linked state folder or an unsafe profile name is refused.
        std::fs::create_dir_all(state_base.join(installation.as_str())).unwrap();
        std::os::unix::fs::symlink(
            temp.path(),
            state_base.join(installation.as_str()).join("default"),
        )
        .unwrap();
        assert!(
            launch(generation.clone(), &digest, true)
                .authorize(&installation, &support, &deploy_root, &state_base)
                .is_err()
        );
        std::fs::remove_file(state_base.join(installation.as_str()).join("default")).unwrap();
        let mut unsafe_profile = launch(generation.clone(), &digest, true);
        if let ModLaunch::Modded { profile, .. } = &mut unsafe_profile {
            *profile = "../vanilla".into();
        }
        assert!(
            unsafe_profile
                .authorize(&installation, &support, &deploy_root, &state_base)
                .is_err()
        );
        assert_eq!(
            launch(generation.clone(), &digest, true)
                .authorize(
                    &installation,
                    &ModSupport::Undeclared,
                    &deploy_root,
                    &state_base
                )
                .unwrap_err(),
            MODDED_LAUNCH_UNAVAILABLE
        );
        assert!(
            launch(generation.clone(), &digest, false)
                .authorize(&installation, &support, &deploy_root, &state_base)
                .is_err()
        );
        assert!(
            launch(temp.path().to_path_buf(), &digest, true)
                .authorize(&installation, &support, &deploy_root, &state_base)
                .is_err()
        );
        let other = InstallationId::derive(&adapter.id, Path::new("/srv/other"));
        assert!(
            launch(generation.clone(), &digest, true)
                .authorize(&other, &support, &deploy_root, &state_base)
                .is_err()
        );
        std::fs::write(generation.join("example.asi"), b"tampered").unwrap();
        assert!(
            launch(generation.clone(), &digest, true)
                .authorize(&installation, &support, &deploy_root, &state_base)
                .unwrap_err()
                .contains("changed")
        );
        let link = deploy_root.join("gen-link");
        std::os::unix::fs::symlink(&generation, &link).unwrap();
        assert!(
            launch(link, &digest, true)
                .authorize(&installation, &support, &deploy_root, &state_base)
                .is_err()
        );
    }
}

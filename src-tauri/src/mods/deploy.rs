//! Transactional deployment generations (M05).
//!
//! A deployment is the mods folder one profile's plan produces, built from
//! isolated library copies inside launcher data: flat, or one folder per mod
//! for a package loader (`ModLayout`). It is never written into
//! a runtime installation: a reviewed modded wrapper would bind it read-only
//! at its fixed sandbox mount (`SandboxMount`), which no current wrapper does.
//!
//! ```text
//! mods/deploy/<installation-id>/<profile>/
//!   current.json        Pointer: the live generation
//!   g000007/            sealed (0500/0400) generation, the staged mods folder
//! transactions/         shared TransactionStore (journal per operation)
//! ```
//!
//! Every change runs in one shared [`crate::transaction::Transaction`]: the
//! generation is built in the transaction's private directory, placed with
//! `place` (never replacing anything), and the pointer is swapped with
//! `replace`. A failure or crash at any point rolls back to the previous
//! pointer and generations, on drop or by [`Deployments::recover`] at
//! startup. Callers hold `Engine::exclusive()` for every operation here, or
//! are the work that it stops first ([`crate::ahead`]); this module adds no
//! lock protocol of its own.
//!
//! A generation records `storage::tree_digest` of its folder, the digest the
//! shared [`ModLaunch::authorize`] re-checks before a modded launch, and the
//! fingerprint of the plan it was built from, so a modded Play can tell
//! whether the profile changed since (see `ModService::prepare`).

use super::consent::ConsentLedger;
use super::domain;
use super::library::{self, Library, ModRecord};
use super::plan::Plan;
use crate::cancel::CancelToken;
use crate::contract::InstallationId;
use crate::mod_contract::ModLaunch;
use crate::transaction::{Recovered, TransactionStore};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

pub const POINTER: &str = "current.json";
pub const POINTER_VERSION: u32 = 1;
const TRANSACTION_KIND: &str = "mod-deploy";

/// One library version in a generation.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DeployedMod {
    pub id: String,
    pub digest: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Generation {
    /// Folder name, `g` and six digits.
    pub name: String,
    /// `storage::tree_digest` of the sealed generation folder.
    pub digest: String,
    pub mods: Vec<DeployedMod>,
    pub files: usize,
    pub created: u64,
    /// [`Plan::fingerprint`] of the plan this generation was built from.
    /// Generations from before v0.9 have none and are rebuilt when needed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
}

/// `current.json`: the live generation of one profile.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Pointer {
    pub version: u32,
    pub installation: InstallationId,
    pub profile: String,
    pub current: Generation,
    /// A generation kept by launchers before v0.9 for rollback. It is
    /// removed with the next deployment and never written again.
    pub previous: Option<Generation>,
}

fn valid_generation(name: &str) -> bool {
    name.len() == 7 && name.starts_with('g') && name[1..].bytes().all(|b| b.is_ascii_digit())
}

fn next_generation(pointer: Option<&Pointer>) -> Result<String, String> {
    let last = pointer.map_or(Ok(0), |pointer| {
        pointer.current.name[1..]
            .parse::<u32>()
            .map_err(|_| "Invalid generation name".to_owned())
    })?;
    let next = last + 1;
    if next > 999_999 {
        return Err("This profile has too many deployments; remove it and deploy again".into());
    }
    Ok(format!("g{next:06}"))
}

fn io(error: std::io::Error) -> String {
    error.to_string()
}

/// Folder below the launcher data directory that holds all modded state.
pub const MOD_STATE: &str = "mod-state";

pub struct Deployments {
    data: PathBuf,
}

impl Deployments {
    pub fn new(data: &Path) -> Self {
        Self {
            data: data.to_path_buf(),
        }
    }

    /// `<data>/mods/deploy`: the only root a modded launch may mount from.
    pub fn root(&self) -> PathBuf {
        self.data.join("mods").join("deploy")
    }

    /// `<data>/mod-state`: modded saves, caches and other mutable state live
    /// in `<installation>/<mod profile>` below it, never in vanilla state.
    #[cfg(test)]
    pub fn state_base(&self) -> PathBuf {
        self.data.join(MOD_STATE)
    }

    fn store(&self) -> Result<TransactionStore, String> {
        TransactionStore::new(&self.data.join("transactions")).map_err(io)
    }

    fn profile_dir(&self, installation: &InstallationId, profile: &str) -> Result<PathBuf, String> {
        if !domain::valid_id(profile) || profile == super::profiles::VANILLA {
            return Err("Invalid mod profile".into());
        }
        crate::archive::resolve_below(
            &self.root(),
            &format!("{}/{profile}", installation.as_str()),
        )
    }

    /// Reads and checks the pointer. `None` when nothing is deployed.
    pub fn pointer(
        &self,
        installation: &InstallationId,
        profile: &str,
    ) -> Result<Option<Pointer>, String> {
        let path = self.profile_dir(installation, profile)?.join(POINTER);
        let pointer: Pointer = match crate::storage::json(&path) {
            Ok(pointer) => pointer,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(format!("The mod deployment record is unreadable: {error}")),
        };
        let generations = std::iter::once(&pointer.current).chain(pointer.previous.as_ref());
        if pointer.version != POINTER_VERSION
            || &pointer.installation != installation
            || pointer.profile != profile
            || generations.clone().any(|generation| {
                !valid_generation(&generation.name)
                    || !domain::valid_digest(&generation.digest)
                    || generation
                        .mods
                        .iter()
                        .any(|m| !domain::valid_id(&m.id) || !domain::valid_digest(&m.digest))
            })
            || pointer
                .previous
                .as_ref()
                .is_some_and(|previous| previous.name == pointer.current.name)
        {
            return Err("The mod deployment record is inconsistent".into());
        }
        Ok(Some(pointer))
    }

    /// Compares one generation folder with its recorded digest.
    fn check(&self, dir: &Path, generation: &Generation) -> Result<PathBuf, String> {
        let path = crate::archive::resolve_below(dir, &generation.name)?;
        if !fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_dir()) {
            return Err(format!("Deployment {} is missing", generation.name));
        }
        let actual = crate::known::tree(&path).map_err(io)?;
        if actual != generation.digest {
            return Err(format!(
                "Deployment {} was modified after it was prepared. Deploy the profile again.",
                generation.name
            ));
        }
        Ok(path)
    }

    /// Verifies the live generation. Returns its pointer and folder.
    pub fn verify(
        &self,
        installation: &InstallationId,
        profile: &str,
    ) -> Result<(Pointer, PathBuf), String> {
        let dir = self.profile_dir(installation, profile)?;
        let pointer = self
            .pointer(installation, profile)?
            .ok_or("This mod profile is not deployed")?;
        let path = self.check(&dir, &pointer.current)?;
        Ok((pointer, path))
    }

    /// Builds a new generation from a deployable plan and makes it live.
    /// Earlier generations are discarded in the same transaction.
    pub fn deploy(
        &self,
        installation: &InstallationId,
        profile: &str,
        plan: &Plan,
        library: &Library,
        now: u64,
        cancel: &CancelToken,
    ) -> Result<Pointer, String> {
        if !plan.deployable() {
            return Err("Resolve the blocking issues in this profile before deploying it".into());
        }
        let dir = self.profile_dir(installation, profile)?;
        let old = self.pointer(installation, profile)?;
        let name = next_generation(old.as_ref())?;

        // Every source file must be the exact library bytes the plan saw.
        let mut records: BTreeMap<&str, ModRecord> = BTreeMap::new();
        let mut bytes = 0u64;
        for staged in &plan.staged {
            if !records.contains_key(staged.digest.as_str()) {
                library.verify_until(&staged.digest, cancel)?;
                records.insert(&staged.digest, library.record(&staged.digest)?);
            }
            let record = &records[staged.digest.as_str()];
            let file = record
                .files
                .iter()
                .find(|file| file.path == staged.path && file.sha256 == staged.sha256)
                .ok_or_else(|| format!("{} is not part of '{}'", staged.path, record.id))?;
            bytes = bytes.saturating_add(file.size);
        }
        crate::storage::private_dir(&dir).map_err(io)?;
        crate::staging::ensure_free_space(&dir, bytes)?;

        let store = self.store()?;
        let mut tx = store
            .begin(TRANSACTION_KIND, Some(installation))
            .map_err(io)?;
        let stage = tx.dir().join("stage");
        fs::create_dir(&stage).map_err(io)?;
        for staged in &plan.staged {
            let record = &records[staged.digest.as_str()];
            let size = record
                .files
                .iter()
                .find(|file| file.path == staged.path)
                .map_or(0, |file| file.size);
            let source =
                crate::archive::resolve_below(&library.content_dir(&staged.digest)?, &staged.path)?;
            let target = crate::archive::resolve_below(&stage, &staged.target)?;
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(io)?;
            }
            let sha = library::isolated_copy(&source, &target, size, cancel)
                .map_err(|error| format!("Cannot copy {}: {error}", staged.path))?;
            if sha != staged.sha256 {
                return Err(format!("{} changed in the library", staged.path));
            }
        }
        for mount in &plan.mount_points {
            let folder = crate::archive::resolve_below(&stage, mount)?;
            if fs::symlink_metadata(&folder).is_ok() {
                return Err(format!("{mount} is part of a mod"));
            }
            fs::create_dir(&folder).map_err(io)?;
        }
        library::seal(&stage).map_err(io)?;
        let digest = crate::storage::tree_digest_until(&stage, cancel).map_err(io)?;
        cancel.check()?;
        let mods: BTreeSet<DeployedMod> = records
            .values()
            .map(|record| DeployedMod {
                id: record.id.clone(),
                digest: record.digest.clone(),
            })
            .collect();
        let pointer = Pointer {
            version: POINTER_VERSION,
            installation: installation.clone(),
            profile: profile.to_owned(),
            current: Generation {
                name: name.clone(),
                digest,
                mods: mods.into_iter().collect(),
                files: plan.staged.len(),
                created: now,
                plan: Some(plan.fingerprint()),
            },
            previous: None,
        };
        tx.place(&stage, &dir.join(&name)).map_err(io)?;
        self.swap_pointer(&mut tx, &dir, &pointer, old.is_some())?;
        // Only the new live generation is kept.
        if let Some(old) = old {
            for stale in std::iter::once(old.current).chain(old.previous) {
                let path = dir.join(&stale.name);
                if fs::symlink_metadata(&path).is_ok() {
                    tx.remove(&path).map_err(io)?;
                }
            }
        }
        tx.commit().map_err(io)?;
        Ok(pointer)
    }

    fn swap_pointer(
        &self,
        tx: &mut crate::transaction::Transaction,
        dir: &Path,
        pointer: &Pointer,
        replace: bool,
    ) -> Result<(), String> {
        let staged = tx.dir().join(POINTER);
        crate::storage::write_json(&staged, pointer).map_err(io)?;
        let live = dir.join(POINTER);
        if replace {
            tx.replace(&staged, &live).map_err(io)
        } else {
            tx.place(&staged, &live).map_err(io)
        }
    }

    /// Removes every generation of one profile. Vanilla play never depends on
    /// a deployment, so this is always safe.
    pub fn undeploy(&self, installation: &InstallationId, profile: &str) -> Result<(), String> {
        let dir = self.profile_dir(installation, profile)?;
        if fs::symlink_metadata(&dir).is_err() {
            return Ok(());
        }
        let store = self.store()?;
        let mut tx = store
            .begin(TRANSACTION_KIND, Some(installation))
            .map_err(io)?;
        tx.remove(&dir).map_err(io)?;
        tx.commit().map_err(io)
    }

    /// Removes every generation of every profile of one installation, in one
    /// transaction. Used when the installation can no longer be trusted with
    /// its deployments and the profile document cannot say which exist.
    pub fn undeploy_installation(&self, installation: &InstallationId) -> Result<(), String> {
        let dir = crate::archive::resolve_below(&self.root(), installation.as_str())?;
        if fs::symlink_metadata(&dir).is_err() {
            return Ok(());
        }
        let store = self.store()?;
        let mut tx = store
            .begin(TRANSACTION_KIND, Some(installation))
            .map_err(io)?;
        tx.remove(&dir).map_err(io)?;
        tx.commit().map_err(io)
    }

    /// The profiles whose generation has this library version. An unreadable
    /// record refuses the answer rather than under-reporting.
    pub fn with(&self, digest: &str) -> Result<Vec<(InstallationId, String)>, String> {
        let mut found = vec![];
        let Ok(installations) = fs::read_dir(self.root()) else {
            return Ok(found);
        };
        for installation in installations.flatten() {
            let name = installation.file_name();
            let id = InstallationId::parse(name.to_str().unwrap_or_default())
                .map_err(|_| "The mod deployment folder contains an unexpected entry")?;
            for profile in fs::read_dir(installation.path()).map_err(io)?.flatten() {
                let profile = profile.file_name();
                let profile = profile.to_str().unwrap_or_default();
                if let Some(pointer) = self.pointer(&id, profile)?
                    && std::iter::once(&pointer.current)
                        .chain(&pointer.previous)
                        .flat_map(|generation| &generation.mods)
                        .any(|deployed| deployed.digest == digest)
                {
                    found.push((id.clone(), profile.to_owned()));
                }
            }
        }
        Ok(found)
    }

    /// Rolls back interrupted deployments. Run at startup under the
    /// operation lease, before any pointer is read.
    pub fn recover(&self) -> Result<Vec<Recovered>, String> {
        Ok(self.store()?.recover())
    }

    /// What this profile would contribute to a launch: the verified live
    /// generation and whether every deployed version has execution consent.
    /// The result must still pass the shared [`ModLaunch::authorize`], which
    /// refuses while no reviewed, verified mod contract exists.
    pub fn launch(
        &self,
        installation: &InstallationId,
        profile: &str,
        library: &Library,
        consent: &ConsentLedger,
    ) -> Result<ModLaunch, String> {
        let (pointer, deployment) = self.verify(installation, profile)?;
        let mut consented = true;
        for deployed in &pointer.current.mods {
            let record = library.record(&deployed.digest)?;
            consented &= consent.granted(&record);
        }
        Ok(ModLaunch::Modded {
            installation: installation.clone(),
            profile: profile.to_string(),
            deployment,
            digest: pointer.current.digest,
            consented,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mod_contract::{MODDED_LAUNCH_UNAVAILABLE, ModContract, ModPolicy, ModSupport};
    use crate::mods::domain::tests::x64_dll;
    use crate::mods::plan::{self, ModInput};
    use std::os::unix::fs::PermissionsExt;

    const PROFILE: &str = "default";

    fn installation() -> InstallationId {
        InstallationId::parse("cnf-v124-amd.037de6c51b5e8012").unwrap()
    }

    fn contract() -> ModContract {
        let adapter = crate::adapters::roster(false)
            .into_iter()
            .find(|adapter| adapter.id == "cnf-v124-amd")
            .unwrap();
        crate::mod_contract::tests::synthetic(&adapter)
    }

    struct Fixture {
        _data: tempfile::TempDir,
        _sources: tempfile::TempDir,
        library: Library,
        deployments: Deployments,
        sources: PathBuf,
    }

    fn fixture() -> Fixture {
        let data = tempfile::tempdir().unwrap();
        let sources = tempfile::tempdir().unwrap();
        Fixture {
            library: Library::new(data.path()),
            deployments: Deployments::new(data.path()),
            sources: sources.path().to_path_buf(),
            _data: data,
            _sources: sources,
        }
    }

    impl Fixture {
        fn import(&self, id: &str, files: &[(&str, &[u8])]) -> ModRecord {
            let folder = self.sources.join(id);
            let _ = fs::remove_dir_all(&folder);
            for (path, bytes) in files {
                let path = folder.join(path);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, bytes).unwrap();
            }
            let preview = self.library.preview_folder(&folder).unwrap();
            self.library
                .import_folder(&folder, &preview.scan.digest, Some(id), 1)
                .unwrap()
                .record()
                .clone()
        }
    }

    fn plan_for(records: &[&ModRecord], contract: Option<&ModContract>) -> Plan {
        let inputs: Vec<ModInput> = records
            .iter()
            .map(|record| ModInput {
                id: &record.id,
                digest: &record.digest,
                enabled: true,
                manifest: record.manifest.as_ref(),
                files: &record.files,
                consented: true,
                listed: false,
            })
            .collect();
        plan::analyse(&inputs, contract, &BTreeMap::new())
    }

    /// PengVIn's layout: one sealed folder per mod, named after its ID, and
    /// an empty `.pengvin` folder for the wrapper to bind writable state on.
    #[test]
    fn a_package_deployment_has_one_folder_per_mod_and_the_state_mount() {
        let f = fixture();
        let so = crate::mods::domain::tests::x64_so();
        let wear = f.import(
            "villain-wear",
            &[
                ("mod.toml", b"name = \"Wear\""),
                ("libvillain_wear.so", &so),
            ],
        );
        let test = f.import(
            "cnf-testmod",
            &[("mod.toml", b"name = \"Test\""), ("libtest.so", &so)],
        );
        let mut adapter = crate::adapters::roster(false).remove(0);
        adapter.platform = crate::adapters::Platform::NativeLinux;
        adapter.mods =
            Some(serde_json::from_str(r#"{"formats":["so"],"stateDir":".pengvin"}"#).unwrap());
        let contract = ModContract::declared(&adapter).unwrap();
        let plan = plan_for(&[&wear, &test], Some(&contract));
        assert!(plan.deployable(), "{:?}", plan.issues);
        let pointer = f
            .deployments
            .deploy(
                &installation(),
                PROFILE,
                &plan,
                &f.library,
                5,
                &CancelToken::new(),
            )
            .unwrap();
        let (_, root) = f.deployments.verify(&installation(), PROFILE).unwrap();
        let mut entries: Vec<String> = fs::read_dir(&root)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        entries.sort();
        assert_eq!(entries, [".pengvin", "cnf-testmod", "villain-wear"]);
        assert_eq!(fs::read_dir(root.join(".pengvin")).unwrap().count(), 0);
        assert_eq!(
            fs::read(root.join("villain-wear/libvillain_wear.so")).unwrap(),
            so
        );
        assert_eq!(
            fs::read(root.join("cnf-testmod/mod.toml")).unwrap(),
            b"name = \"Test\""
        );
        assert_eq!(pointer.current.files, 4);
        assert_eq!(
            pointer.current.plan.as_deref(),
            Some(plan.fingerprint().as_str())
        );
        // Sealed like every generation: nothing in it is writable.
        for path in [
            root.clone(),
            root.join(".pengvin"),
            root.join("villain-wear"),
        ] {
            assert_eq!(
                fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o500
            );
        }
    }

    #[test]
    fn deployment_is_refused_without_a_reviewed_contract() {
        let f = fixture();
        let overlay = f.import("overlay", &[("overlay.asi", &x64_dll())]);
        let plan = plan_for(&[&overlay], None);
        let error = f
            .deployments
            .deploy(
                &installation(),
                PROFILE,
                &plan,
                &f.library,
                1,
                &CancelToken::new(),
            )
            .unwrap_err();
        assert!(error.contains("blocking issues"), "{error}");
        assert!(!f.deployments.root().exists());
    }

    #[test]
    fn generations_are_sealed_isolated_copies_and_replace_each_other() {
        let f = fixture();
        let contract = contract();
        let dll = x64_dll();
        let overlay = f.import(
            "overlay",
            &[("overlay.asi", &dll), ("overlay/config.ini", b"a=1")],
        );
        let hud = f.import("hud", &[("hud.dll", &dll)]);
        let inst = installation();

        let first = f
            .deployments
            .deploy(
                &inst,
                PROFILE,
                &plan_for(&[&overlay], Some(&contract)),
                &f.library,
                10,
                &CancelToken::new(),
            )
            .unwrap();
        assert_eq!(first.current.name, "g000001");
        assert!(first.previous.is_none());
        let (_, folder) = f.deployments.verify(&inst, PROFILE).unwrap();
        let copy = folder.join("overlay.asi");
        let original = f
            .library
            .content_dir(&overlay.digest)
            .unwrap()
            .join("overlay.asi");
        use std::os::unix::fs::MetadataExt;
        assert_ne!(
            fs::metadata(&copy).unwrap().ino(),
            fs::metadata(&original).unwrap().ino(),
            "a deployment never shares an inode with the library"
        );
        assert_eq!(fs::metadata(&copy).unwrap().mode() & 0o777, 0o400);
        assert_eq!(fs::metadata(&folder).unwrap().mode() & 0o777, 0o500);

        let second = f
            .deployments
            .deploy(
                &inst,
                PROFILE,
                &plan_for(&[&overlay, &hud], Some(&contract)),
                &f.library,
                11,
                &CancelToken::new(),
            )
            .unwrap();
        assert_eq!(second.current.name, "g000002");
        assert!(second.previous.is_none());
        assert_eq!(second.current.files, 3);
        assert_ne!(second.current.plan, first.current.plan);

        let third = f
            .deployments
            .deploy(
                &inst,
                PROFILE,
                &plan_for(&[&hud], Some(&contract)),
                &f.library,
                12,
                &CancelToken::new(),
            )
            .unwrap();
        // Only the live generation is kept.
        let dir = f.deployments.root().join(inst.as_str()).join(PROFILE);
        assert!(!dir.join("g000001").exists() && !dir.join("g000002").exists());
        assert!(dir.join("g000003").is_dir());
        assert_eq!(f.deployments.verify(&inst, PROFILE).unwrap().0, third);
        let here = vec![(inst.clone(), PROFILE.to_owned())];
        assert_eq!(f.deployments.with(&hud.digest).unwrap(), here);
        assert!(f.deployments.with(&overlay.digest).unwrap().is_empty());

        let fourth = f
            .deployments
            .deploy(
                &inst,
                PROFILE,
                &plan_for(&[&overlay, &hud], Some(&contract)),
                &f.library,
                13,
                &CancelToken::new(),
            )
            .unwrap();
        assert_eq!(fourth.current.plan, second.current.plan);
        assert_eq!(f.deployments.with(&overlay.digest).unwrap(), here);
        assert_eq!(f.deployments.with(&hud.digest).unwrap(), here);
        f.deployments.undeploy(&inst, PROFILE).unwrap();
        assert!(!dir.exists());
        assert!(f.deployments.with(&overlay.digest).unwrap().is_empty());
        assert!(f.deployments.recover().unwrap().is_empty());
    }

    #[test]
    fn a_failed_deployment_rolls_back_to_the_previous_generation() {
        let f = fixture();
        let contract = contract();
        let dll = x64_dll();
        let overlay = f.import("overlay", &[("overlay.asi", &dll)]);
        let hud = f.import("hud", &[("hud.dll", &dll)]);
        let inst = installation();
        let first = f
            .deployments
            .deploy(
                &inst,
                PROFILE,
                &plan_for(&[&overlay], Some(&contract)),
                &f.library,
                1,
                &CancelToken::new(),
            )
            .unwrap();
        let dir = f.deployments.root().join(inst.as_str()).join(PROFILE);
        let pointer_bytes = fs::read(dir.join(POINTER)).unwrap();
        for point in ["intent", "rename", "commit"] {
            crate::transaction::FAIL_AT.with(|fail| fail.set(Some(point)));
            let result = f.deployments.deploy(
                &inst,
                PROFILE,
                &plan_for(&[&overlay, &hud], Some(&contract)),
                &f.library,
                2,
                &CancelToken::new(),
            );
            crate::transaction::FAIL_AT.with(|fail| fail.set(None));
            assert!(result.is_err(), "{point}");
            assert_eq!(
                fs::read(dir.join(POINTER)).unwrap(),
                pointer_bytes,
                "{point}"
            );
            assert!(!dir.join("g000002").exists(), "{point}");
            let (pointer, _) = f.deployments.verify(&inst, PROFILE).unwrap();
            assert_eq!(pointer.current, first.current);
        }
        assert!(f.deployments.recover().unwrap().is_empty());
    }

    #[test]
    fn a_pointer_from_an_earlier_launcher_is_read_and_cleaned_up() {
        let f = fixture();
        let contract = contract();
        let overlay = f.import("overlay", &[("overlay.asi", &x64_dll())]);
        let inst = installation();
        let plan = plan_for(&[&overlay], Some(&contract));
        f.deployments
            .deploy(&inst, PROFILE, &plan, &f.library, 1, &CancelToken::new())
            .unwrap();
        // v0.8 kept a previous generation and recorded no plan.
        let dir = f.deployments.root().join(inst.as_str()).join(PROFILE);
        let mut value: serde_json::Value =
            serde_json::from_slice(&fs::read(dir.join(POINTER)).unwrap()).unwrap();
        value["current"].as_object_mut().unwrap().remove("plan");
        let mut previous = value["current"].clone();
        previous["name"] = "g000000".into();
        value["previous"] = previous;
        fs::write(dir.join(POINTER), serde_json::to_vec(&value).unwrap()).unwrap();
        fs::create_dir(dir.join("g000000")).unwrap();

        let (old, _) = f.deployments.verify(&inst, PROFILE).unwrap();
        assert!(old.current.plan.is_none() && old.previous.is_some());
        let new = f
            .deployments
            .deploy(&inst, PROFILE, &plan, &f.library, 2, &CancelToken::new())
            .unwrap();
        assert_eq!(new.current.plan, Some(plan.fingerprint()));
        assert!(new.previous.is_none());
        assert!(!dir.join("g000000").exists() && !dir.join("g000001").exists());
    }

    #[test]
    fn tampering_and_inconsistent_records_are_detected() {
        let f = fixture();
        let contract = contract();
        let overlay = f.import("overlay", &[("overlay.asi", &x64_dll())]);
        let inst = installation();
        f.deployments
            .deploy(
                &inst,
                PROFILE,
                &plan_for(&[&overlay], Some(&contract)),
                &f.library,
                1,
                &CancelToken::new(),
            )
            .unwrap();
        let (_, folder) = f.deployments.verify(&inst, PROFILE).unwrap();
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(folder.join("added.ini"), b"x").unwrap();
        let error = f.deployments.verify(&inst, PROFILE).unwrap_err();
        assert!(error.contains("modified after it was prepared"), "{error}");

        // A pointer for another installation is refused, not followed.
        let other = InstallationId::parse("cnf-v124-amd.0000000000000001").unwrap();
        let dir = f.deployments.root().join(inst.as_str()).join(PROFILE);
        let mut value: serde_json::Value =
            serde_json::from_slice(&fs::read(dir.join(POINTER)).unwrap()).unwrap();
        value["installation"] = other.as_str().into();
        fs::write(dir.join(POINTER), serde_json::to_vec(&value).unwrap()).unwrap();
        assert!(f.deployments.pointer(&inst, PROFILE).is_err());
        assert!(f.deployments.with(&overlay.digest).is_err());
        assert!(f.deployments.profile_dir(&inst, "vanilla").is_err());
        assert!(f.deployments.profile_dir(&inst, "../x").is_err());
    }

    /// Mutable state of modded sessions (saves, caches, shader caches, config
    /// and the Wine prefix) is separate per installation and mod profile,
    /// never inside vanilla state or the deployment, survives undeploy, and
    /// cannot be redirected into vanilla state through a link.
    #[test]
    fn modded_state_is_isolated_from_vanilla_and_between_profiles() {
        use crate::mod_contract::{StateKind, WinePrefix};
        let f = fixture();
        let contract = contract();
        let adapter = crate::adapters::roster(false)
            .into_iter()
            .find(|adapter| adapter.id == "cnf-v124-amd")
            .unwrap();
        let support = ModSupport::derive(
            crate::contract::ContractSource::Reviewed,
            &adapter,
            &ModPolicy::verifying(std::slice::from_ref(&contract)),
            std::slice::from_ref(&contract),
        );
        let overlay = f.import("overlay", &[("overlay.asi", &x64_dll())]);
        let mut ledger = ConsentLedger::default();
        ledger.grant(&overlay, 1);
        let a = installation();
        let b = InstallationId::parse("cnf-v124-amd.00000000000000b0").unwrap();
        let root = f.deployments.root();
        let state = f.deployments.state_base();
        let data = state.parent().unwrap().to_path_buf();
        let mut launches = vec![];
        for (inst, profile) in [(&a, "default"), (&a, "night"), (&b, "default")] {
            f.deployments
                .deploy(
                    inst,
                    profile,
                    &plan_for(&[&overlay], Some(&contract)),
                    &f.library,
                    1,
                    &CancelToken::new(),
                )
                .unwrap();
            let launch = f
                .deployments
                .launch(inst, profile, &f.library, &ledger)
                .unwrap()
                .authorize(inst, &support, &root, &state)
                .unwrap()
                .unwrap();
            launches.push((inst.clone(), profile, launch));
        }

        let vanilla_profile = adapter.profile.clone();
        let mut sources = vec![];
        for (inst, profile, launch) in &launches {
            assert_eq!(launch.state_root, state.join(inst.as_str()).join(profile));
            assert_eq!(launch.state.wine_prefix, WinePrefix::Isolated);
            let kinds: Vec<StateKind> = launch.bindings.iter().map(|b| b.slot.kind).collect();
            for kind in [
                StateKind::Saves,
                StateKind::Cache,
                StateKind::ShaderCache,
                StateKind::WinePrefix,
                StateKind::Config,
            ] {
                assert!(kinds.contains(&kind), "{kind:?} is bound for {profile}");
            }
            assert_ne!(launch.backup_profile, vanilla_profile);
            for binding in &launch.bindings {
                assert!(binding.source.starts_with(&launch.state_root));
                assert!(!binding.source.starts_with(&root), "not in the deployment");
                assert!(!binding.source.starts_with(data.join("mods")));
                assert!(!binding.source.starts_with(data.join("runtime-state")));
                assert!(!binding.source.starts_with(data.join("backups")));
                sources.push(binding.source.clone());
            }
            // The deployment itself is mounted read-only from elsewhere.
            assert!(launch.source.starts_with(&root));
        }
        // No two profiles or installations share any state directory.
        for (i, one) in sources.iter().enumerate() {
            for other in &sources[i + 1..] {
                assert!(!one.starts_with(other) && !other.starts_with(one));
            }
        }
        let backups: std::collections::BTreeSet<&String> =
            launches.iter().map(|(_, _, l)| &l.backup_profile).collect();
        assert_eq!(backups.len(), 2, "one backup profile per mod profile name");

        // Undeploying never deletes modded saves.
        let saves = launches[0]
            .2
            .bindings
            .iter()
            .find(|b| b.slot.kind == StateKind::Saves)
            .unwrap()
            .source
            .clone();
        fs::create_dir_all(&saves).unwrap();
        fs::write(saves.join("slot1.sav"), b"modded save").unwrap();
        f.deployments.undeploy(&a, "default").unwrap();
        f.deployments.undeploy_installation(&a).unwrap();
        assert_eq!(fs::read(saves.join("slot1.sav")).unwrap(), b"modded save");

        // A link cannot point modded state at vanilla saves.
        let vanilla = data.join("vanilla-saves");
        fs::create_dir_all(&vanilla).unwrap();
        fs::write(vanilla.join("slot1.sav"), b"vanilla save").unwrap();
        fs::remove_dir_all(state.join(b.as_str())).ok();
        std::os::unix::fs::symlink(&vanilla, state.join(b.as_str())).unwrap();
        let launch = f
            .deployments
            .launch(&b, "default", &f.library, &ledger)
            .unwrap();
        assert!(launch.authorize(&b, &support, &root, &state).is_err());
        assert_eq!(
            fs::read(vanilla.join("slot1.sav")).unwrap(),
            b"vanilla save"
        );
    }

    #[test]
    fn a_modded_launch_needs_the_shared_authorization() {
        let f = fixture();
        let contract = contract();
        let overlay = f.import("overlay", &[("overlay.asi", &x64_dll())]);
        let inst = installation();
        f.deployments
            .deploy(
                &inst,
                PROFILE,
                &plan_for(&[&overlay], Some(&contract)),
                &f.library,
                1,
                &CancelToken::new(),
            )
            .unwrap();
        let mut ledger = ConsentLedger::default();
        let launch = f
            .deployments
            .launch(&inst, PROFILE, &f.library, &ledger)
            .unwrap();
        assert!(matches!(
            launch,
            ModLaunch::Modded {
                consented: false,
                ..
            }
        ));
        ledger.grant(&overlay, 5);
        let launch = f
            .deployments
            .launch(&inst, PROFILE, &f.library, &ledger)
            .unwrap();
        assert!(matches!(
            launch,
            ModLaunch::Modded {
                consented: true,
                ..
            }
        ));

        // Today no runtime has mod support: authorization always refuses.
        let root = f.deployments.root();
        let state = f.deployments.state_base();
        assert_eq!(
            launch
                .authorize(&inst, &ModSupport::Undeclared, &root, &state)
                .unwrap_err(),
            MODDED_LAUNCH_UNAVAILABLE
        );
        // With a synthetic, verified contract the same deployment passes,
        // and only into the contract's fixed mount.
        let adapter = crate::adapters::roster(false)
            .into_iter()
            .find(|adapter| adapter.id == "cnf-v124-amd")
            .unwrap();
        let support = ModSupport::derive(
            crate::contract::ContractSource::Reviewed,
            &adapter,
            &ModPolicy::verifying(std::slice::from_ref(&contract)),
            &[contract],
        );
        let authorized = launch
            .authorize(&inst, &support, &root, &state)
            .unwrap()
            .unwrap();
        assert_eq!(authorized.mount.path(), "/app-cnf/mods");
        // Modded state is separate per installation and mod profile.
        assert_eq!(
            authorized.state_root,
            state.join(inst.as_str()).join(PROFILE)
        );
        assert!(authorized.backup_profile.ends_with(PROFILE));
        let other = InstallationId::parse("cnf-v124-amd.0000000000000001").unwrap();
        assert!(launch.authorize(&other, &support, &root, &state).is_err());
    }
}

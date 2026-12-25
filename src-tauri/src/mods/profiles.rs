//! Per-installation mod profiles (M03): the `mod-profiles.json` model.
//!
//! - Keyed by installation identifier, never by runtime ID, so two
//!   installations of one runtime keep separate profiles. The key uses the
//!   shared `<runtime-id>.<hex16>` format of `contract::InstallationId`; this
//!   branch validates the format locally until the shared foundation lands.
//! - Whether Play loads mods is the user's Play choice, not part of this
//!   document. Vanilla never depends on any mod, deployment or consent.
//! - A profile whose installation is no longer discovered is *detached*: kept
//!   unchanged, shown, never deleted automatically. It moves to a new
//!   installation only through [`ModProfiles::relocate`], which the shared
//!   explicit relocation mechanism will call.
//! - Each modded profile has its own mutable state below
//!   `<data>/mod-state/<installation>/<profile>`, so a modded session never
//!   writes vanilla saves.
//! - Consent grants live per installation ([`ConsentLedger`]).
//!
//! Persistence follows DATA-MIGRATION.md: explicit `version`, newer and
//! malformed documents are refused without being rewritten, unknown top-level
//! fields are preserved. The document joins the migration set as dataset v4
//! (reserved for M03) once the shared foundation's v3 has landed; until then
//! nothing in the application reads or writes it.

use super::consent::ConsentLedger;
use super::domain;
use super::library::ModRecord;
use super::plan::{self, Issue, ModInput, Plan};
use crate::mod_contract::ModContract;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::Path;

pub const DOCUMENT: &str = "mod-profiles.json";
pub const MOD_PROFILES_VERSION: u32 = 1;
pub const MAX_PROFILES: usize = 32;
pub const MAX_PROFILE_MODS: usize = 256;
const MAX_DOCUMENT_BYTES: u64 = 16 * 1024 * 1024;
/// Reserved: "vanilla" is the absence of a profile, never a profile ID.
pub const VANILLA: &str = "vanilla";

/// Validates an installation key with the shared C01 parser
/// ([`crate::contract::InstallationId::parse`]); there is no second format.
pub fn valid_installation_key(value: &str) -> bool {
    crate::contract::InstallationId::parse(value).is_ok()
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProfileMod {
    pub id: String,
    /// The library version this profile uses.
    pub digest: String,
    pub enabled: bool,
    /// The version it used before, to go back to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous: Option<String>,
    /// The user wants to stay on this version.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Profile {
    pub name: String,
    #[serde(default)]
    pub mods: Vec<ProfileMod>,
    /// Lower-case collided path → winning mod ID, chosen explicitly.
    #[serde(default)]
    pub resolutions: BTreeMap<String, String>,
    pub created: u64,
    pub updated: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InstallationProfiles {
    /// The profile modded Play uses; `None` means the Default profile, or
    /// the first one when there is no Default (see [`Self::active`]).
    #[serde(default)]
    pub selected: Option<String>,
    #[serde(default)]
    pub profiles: BTreeMap<String, Profile>,
    #[serde(default)]
    pub consent: ConsentLedger,
}

/// Id and name of the profile created for the first installed mod.
pub const DEFAULT_PROFILE: (&str, &str) = ("default", "Default");

impl InstallationProfiles {
    /// The profile modded Play uses.
    pub fn active(&self) -> Option<&str> {
        self.selected
            .as_deref()
            .filter(|id| self.profiles.contains_key(*id))
            .or_else(|| {
                self.profiles
                    .contains_key(DEFAULT_PROFILE.0)
                    .then_some(DEFAULT_PROFILE.0)
            })
            .or_else(|| self.profiles.keys().next().map(String::as_str))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModProfiles {
    pub version: u32,
    #[serde(default)]
    pub installations: BTreeMap<String, InstallationProfiles>,
    /// Unknown top-level fields written by a newer launcher are preserved.
    #[serde(flatten)]
    pub extra: BTreeMap<String, serde_json::Value>,
}

impl Default for ModProfiles {
    fn default() -> Self {
        Self {
            version: MOD_PROFILES_VERSION,
            installations: BTreeMap::new(),
            extra: BTreeMap::new(),
        }
    }
}

fn name_problem(name: &str) -> Option<String> {
    if name.trim().is_empty() {
        Some("Profile name is empty".into())
    } else if name.chars().count() > 80 {
        Some("Profile name is longer than 80 characters".into())
    } else if name.chars().any(char::is_control) {
        Some("Profile name contains control characters".into())
    } else {
        None
    }
}

impl ModProfiles {
    /// Reads the document. Missing → empty; newer or malformed → error, and
    /// the file is left untouched.
    pub fn load(path: &Path) -> Result<Self, String> {
        let bytes = match crate::storage::regular_file(path) {
            Ok(file) => {
                let mut bytes = vec![];
                io::Read::read_to_end(
                    &mut io::Read::take(file, MAX_DOCUMENT_BYTES + 1),
                    &mut bytes,
                )
                .map_err(|error| format!("Cannot read {}: {error}", path.display()))?;
                bytes
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(format!("Cannot read {}: {error}", path.display())),
        };
        if bytes.len() as u64 > MAX_DOCUMENT_BYTES {
            return Err(format!(
                "{} is too large. The file was not changed.",
                path.display()
            ));
        }
        let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(|error| {
            format!(
                "{} is invalid: {error}. The file was not changed.",
                path.display()
            )
        })?;
        let version = value.get("version").and_then(serde_json::Value::as_u64);
        match version {
            Some(v) if v > u64::from(MOD_PROFILES_VERSION) => {
                return Err(format!(
                    "{} uses mod profile schema {v}; this launcher supports up to {MOD_PROFILES_VERSION}. Update VI Launcher. The file was not changed.",
                    path.display()
                ));
            }
            Some(v) if v >= 1 => {}
            _ => {
                return Err(format!(
                    "{} has no valid version. The file was not changed.",
                    path.display()
                ));
            }
        }
        let document: Self = serde_json::from_value(value).map_err(|error| {
            format!(
                "{} is invalid: {error}. The file was not changed.",
                path.display()
            )
        })?;
        let problems = document.problems();
        if !problems.is_empty() {
            return Err(format!(
                "{} is inconsistent: {}. The file was not changed.",
                path.display(),
                problems.join("; ")
            ));
        }
        Ok(document)
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let problems = self.problems();
        if !problems.is_empty() {
            return Err(format!(
                "Refusing to save mod profiles: {}",
                problems.join("; ")
            ));
        }
        if let Some(parent) = path.parent() {
            crate::storage::private_dir(parent).map_err(|error| error.to_string())?;
        }
        crate::storage::write_json(path, self).map_err(|error| error.to_string())
    }

    /// Every rule the document breaks; empty means valid.
    pub fn problems(&self) -> Vec<String> {
        let mut problems = vec![];
        if self.version != MOD_PROFILES_VERSION {
            problems.push(format!("unsupported version {}", self.version));
        }
        for (installation, entry) in &self.installations {
            if !valid_installation_key(installation) {
                problems.push(format!("invalid installation key '{installation}'"));
            }
            if entry.profiles.len() > MAX_PROFILES {
                problems.push(format!(
                    "{installation} has more than {MAX_PROFILES} profiles"
                ));
            }
            if let Some(selected) = &entry.selected
                && !entry.profiles.contains_key(selected)
            {
                problems.push(format!("{installation} selects a missing profile"));
            }
            for (id, profile) in &entry.profiles {
                if !domain::valid_id(id) || id == VANILLA {
                    problems.push(format!("invalid profile id '{id}'"));
                }
                problems.extend(name_problem(&profile.name));
                if profile.mods.len() > MAX_PROFILE_MODS {
                    problems.push(format!("profile '{id}' has too many mods"));
                }
                let mut seen = BTreeSet::new();
                for item in &profile.mods {
                    let mut digests = std::iter::once(&item.digest).chain(&item.previous);
                    if !domain::valid_id(&item.id) || !digests.all(|one| domain::valid_digest(one))
                    {
                        problems.push(format!("profile '{id}' has an invalid mod entry"));
                    }
                    if !seen.insert(item.id.as_str()) {
                        problems.push(format!("profile '{id}' lists '{}' twice", item.id));
                    }
                }
                for (path, winner) in &profile.resolutions {
                    if path != &path.to_ascii_lowercase()
                        || domain::classify(path).rejected()
                        || !domain::valid_id(winner)
                    {
                        problems.push(format!("profile '{id}' has an invalid resolution"));
                    }
                }
            }
            problems.extend(entry.consent.problems());
        }
        problems
    }

    /// Every library digest any profile refers to, also to go back to. A
    /// library version in this set must not be removed.
    pub fn referenced_digests(&self) -> BTreeSet<String> {
        self.installations
            .values()
            .flat_map(|entry| entry.profiles.values())
            .flat_map(|profile| &profile.mods)
            .flat_map(|item| std::iter::once(&item.digest).chain(&item.previous))
            .cloned()
            .collect()
    }

    fn entry(&mut self, installation: &str) -> Result<&mut InstallationProfiles, String> {
        if !valid_installation_key(installation) {
            return Err("Invalid installation identifier".into());
        }
        Ok(self
            .installations
            .entry(installation.to_owned())
            .or_default())
    }

    fn profile(&mut self, installation: &str, profile: &str) -> Result<&mut Profile, String> {
        self.installations
            .get_mut(installation)
            .and_then(|entry| entry.profiles.get_mut(profile))
            .ok_or_else(|| "That mod profile does not exist".to_owned())
    }

    pub fn create_profile(
        &mut self,
        installation: &str,
        id: &str,
        name: &str,
        now: u64,
    ) -> Result<(), String> {
        if !domain::valid_id(id) || id == VANILLA {
            return Err("A profile id may only contain letters, digits, '-' and '_', and cannot be 'vanilla'".into());
        }
        if let Some(problem) = name_problem(name) {
            return Err(problem);
        }
        let entry = self.entry(installation)?;
        if entry.profiles.contains_key(id) {
            return Err("A profile with that id already exists".into());
        }
        if entry.profiles.len() >= MAX_PROFILES {
            return Err(format!(
                "An installation can have at most {MAX_PROFILES} profiles"
            ));
        }
        entry.profiles.insert(
            id.to_owned(),
            Profile {
                name: name.trim().to_owned(),
                mods: vec![],
                resolutions: BTreeMap::new(),
                created: now,
                updated: now,
            },
        );
        Ok(())
    }

    pub fn rename_profile(
        &mut self,
        installation: &str,
        id: &str,
        name: &str,
        now: u64,
    ) -> Result<(), String> {
        if let Some(problem) = name_problem(name) {
            return Err(problem);
        }
        let profile = self.profile(installation, id)?;
        profile.name = name.trim().to_owned();
        profile.updated = now;
        Ok(())
    }

    /// Deletes a profile. If it was selected, modded Play returns to the
    /// Default profile. Library content is not touched.
    pub fn delete_profile(&mut self, installation: &str, id: &str) -> Result<(), String> {
        let entry = self
            .installations
            .get_mut(installation)
            .ok_or("That mod profile does not exist")?;
        entry
            .profiles
            .remove(id)
            .ok_or("That mod profile does not exist")?;
        if entry.selected.as_deref() == Some(id) {
            entry.selected = None;
        }
        Ok(())
    }

    /// Copies a profile's mods, with their enabled state, versions and
    /// conflict choices, to another installation as a new profile. Only the
    /// mod list moves: consent stays with the installation it was given for,
    /// so code mods ask again before they load there, and the profile's saves
    /// and prepared copy stay behind. Returns the new profile's id.
    pub fn transfer_profile(
        &mut self,
        from: &str,
        profile: &str,
        to: &str,
        now: u64,
    ) -> Result<String, String> {
        if from == to {
            return Err("Choose another installation to transfer the profile to".into());
        }
        let source = self
            .installations
            .get(from)
            .and_then(|entry| entry.profiles.get(profile))
            .ok_or("That mod profile does not exist")?
            .clone();
        let entry = self.entry(to)?;
        if entry.profiles.len() >= MAX_PROFILES {
            return Err(format!(
                "The other installation already has {MAX_PROFILES} profiles"
            ));
        }
        let id = (1..=MAX_PROFILES + 1)
            .map(|n| match n {
                1 => profile.to_owned(),
                n => format!("{profile}-{n}"),
            })
            .find(|id| domain::valid_id(id) && !entry.profiles.contains_key(id))
            .ok_or("No free profile id is left on the other installation")?;
        entry.profiles.insert(
            id.clone(),
            Profile {
                name: source.name,
                mods: source.mods,
                resolutions: source.resolutions,
                created: now,
                updated: now,
            },
        );
        Ok(id)
    }

    /// Chooses the profile modded Play uses; `None` returns to Default.
    pub fn select(&mut self, installation: &str, profile: Option<&str>) -> Result<(), String> {
        let entry = self.entry(installation)?;
        if let Some(id) = profile
            && !entry.profiles.contains_key(id)
        {
            return Err("That mod profile does not exist".into());
        }
        entry.selected = profile.map(str::to_owned);
        Ok(())
    }

    /// Adds a library version to a profile, disabled. A mod appears at most
    /// once per profile; use [`Self::update_mod`] to change its version.
    pub fn add_mod(
        &mut self,
        installation: &str,
        profile: &str,
        record: &ModRecord,
        now: u64,
    ) -> Result<(), String> {
        let profile = self.profile(installation, profile)?;
        if profile.mods.iter().any(|item| item.id == record.id) {
            return Err(format!(
                "'{}' is already in this profile. Update it instead.",
                record.id
            ));
        }
        if profile.mods.len() >= MAX_PROFILE_MODS {
            return Err("This profile cannot hold more mods".into());
        }
        profile.mods.push(ProfileMod {
            id: record.id.clone(),
            digest: record.digest.clone(),
            enabled: false,
            previous: None,
            locked: false,
        });
        profile.updated = now;
        Ok(())
    }

    /// Switches a mod to another library version of the same mod ID, and
    /// remembers the one it had before an update from the list. The enabled flag is kept; consent is not,
    /// because it is bound to the previous version's identity.
    pub fn update_mod(
        &mut self,
        installation: &str,
        profile: &str,
        record: &ModRecord,
        now: u64,
    ) -> Result<(), String> {
        let profile = self.profile(installation, profile)?;
        let item = profile
            .mods
            .iter_mut()
            .find(|item| item.id == record.id)
            .ok_or("That mod is not in this profile")?;
        if item.digest != record.digest {
            let had = std::mem::replace(&mut item.digest, record.digest.clone());
            // Versions from disk stay in the library until the user removes
            // them there, and can be chosen there.
            item.previous = record.source.asset.is_some().then_some(had);
            item.locked = false;
            profile.updated = now;
        }
        Ok(())
    }

    /// Takes the last change of a mod's version back and stays there, or the
    /// next update would undo it.
    pub fn go_back(
        &mut self,
        installation: &str,
        profile: &str,
        mod_id: &str,
        now: u64,
    ) -> Result<(), String> {
        let profile = self.profile(installation, profile)?;
        let item = profile
            .mods
            .iter_mut()
            .find(|item| item.id == mod_id)
            .ok_or("That mod is not in this profile")?;
        item.digest = item
            .previous
            .take()
            .ok_or("There is no earlier version to go back to")?;
        item.locked = true;
        profile.updated = now;
        Ok(())
    }

    /// Keeps a mod on its version, or lets it be updated again.
    pub fn set_locked(
        &mut self,
        installation: &str,
        profile: &str,
        mod_id: &str,
        locked: bool,
    ) -> Result<(), String> {
        let item = self
            .profile(installation, profile)?
            .mods
            .iter_mut()
            .find(|item| item.id == mod_id)
            .ok_or("That mod is not in this profile")?;
        item.locked = locked;
        Ok(())
    }

    pub fn set_enabled(
        &mut self,
        installation: &str,
        profile: &str,
        mod_id: &str,
        enabled: bool,
        now: u64,
    ) -> Result<(), String> {
        let profile = self.profile(installation, profile)?;
        let item = profile
            .mods
            .iter_mut()
            .find(|item| item.id == mod_id)
            .ok_or("That mod is not in this profile")?;
        item.enabled = enabled;
        profile.updated = now;
        Ok(())
    }

    /// Removes a mod from a profile, with its conflict resolutions. The
    /// library version stays until it is removed explicitly.
    pub fn remove_mod(
        &mut self,
        installation: &str,
        profile: &str,
        mod_id: &str,
        now: u64,
    ) -> Result<(), String> {
        let profile = self.profile(installation, profile)?;
        let before = profile.mods.len();
        profile.mods.retain(|item| item.id != mod_id);
        if profile.mods.len() == before {
            return Err("That mod is not in this profile".into());
        }
        profile.resolutions.retain(|_, winner| winner != mod_id);
        profile.updated = now;
        Ok(())
    }

    /// Records the user's explicit winner for a collided path, or clears it.
    pub fn resolve(
        &mut self,
        installation: &str,
        profile: &str,
        path: &str,
        winner: Option<&str>,
        now: u64,
    ) -> Result<(), String> {
        let profile = self.profile(installation, profile)?;
        let key = path.to_ascii_lowercase();
        match winner {
            Some(winner) => {
                if !profile.mods.iter().any(|item| item.id == winner) {
                    return Err("The winning mod is not in this profile".into());
                }
                profile.resolutions.insert(key, winner.to_owned());
            }
            None => {
                profile.resolutions.remove(&key);
            }
        }
        profile.updated = now;
        Ok(())
    }

    /// Moves every profile and grant of a relocated installation to its new
    /// identifier. Refused when the target already has profiles, so nothing is
    /// ever merged or overwritten implicitly.
    pub fn relocate(&mut self, from: &str, to: &str) -> Result<(), String> {
        if !valid_installation_key(to) {
            return Err("Invalid installation identifier".into());
        }
        if self
            .installations
            .get(to)
            .is_some_and(|entry| !entry.profiles.is_empty() || !entry.consent.0.is_empty())
        {
            return Err("The new installation already has mod profiles".into());
        }
        let entry = self
            .installations
            .remove(from)
            .ok_or("No mod profiles belong to that installation")?;
        self.installations.insert(to.to_owned(), entry);
        Ok(())
    }

    /// Analyses one profile against the library and the installation's
    /// capability. Profile entries whose version is missing from the library
    /// block deployment.
    pub fn analyse(
        &self,
        installation: &str,
        profile: &str,
        library: &[ModRecord],
        capability: Option<&ModContract>,
    ) -> Result<Plan, String> {
        let entry = self
            .installations
            .get(installation)
            .ok_or("That mod profile does not exist")?;
        let chosen = entry
            .profiles
            .get(profile)
            .ok_or("That mod profile does not exist")?;
        let mut missing = vec![];
        let mut inputs = vec![];
        for item in &chosen.mods {
            match library
                .iter()
                .find(|record| record.digest == item.digest && record.id == item.id)
            {
                Some(record) => inputs.push(ModInput {
                    id: &record.id,
                    digest: &record.digest,
                    enabled: item.enabled,
                    manifest: record.manifest.as_ref(),
                    files: &record.files,
                    consented: entry.consent.granted(record),
                    listed: record.source.asset.is_some(),
                }),
                None if item.enabled => missing.push(Issue::MissingFromLibrary {
                    id: item.id.clone(),
                    digest: item.digest.clone(),
                }),
                None => {}
            }
        }
        let mut plan = plan::analyse(&inputs, capability, &chosen.resolutions);
        plan.issues.extend(missing);
        Ok(plan)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mods::consent::tests::record;

    const A: &str = "cnf-v124-amd.0123456789abcdef";
    const B: &str = "cnf-v124-amd.fedcba9876543210";

    #[test]
    fn installation_keys_follow_the_shared_identifier_format() {
        assert!(valid_installation_key(A));
        for bad in [
            "cnf-v124-amd",
            "cnf-v124-amd.0123456789ABCDEF",
            "cnf-v124-amd.0123",
            "../x.0123456789abcdef",
            ".0123456789abcdef",
        ] {
            assert!(!valid_installation_key(bad), "{bad}");
        }
    }

    #[test]
    fn profiles_are_per_installation_and_vanilla_is_the_default() {
        let mut doc = ModProfiles::default();
        doc.create_profile(A, "default", "Default", 1).unwrap();
        assert_eq!(doc.installations[A].selected, None);
        assert!(!doc.installations.contains_key(B));
        assert!(doc.create_profile(A, "default", "Again", 1).is_err());
        assert!(doc.create_profile(A, VANILLA, "Vanilla", 1).is_err());
        assert!(doc.create_profile(A, "bad id", "x", 1).is_err());
        assert!(doc.create_profile("not-a-key", "p", "x", 1).is_err());
        doc.rename_profile(A, "default", "  Main  ", 2).unwrap();
        assert_eq!(doc.installations[A].profiles["default"].name, "Main");
        assert!(doc.rename_profile(A, "default", "", 2).is_err());
        doc.select(A, Some("default")).unwrap();
        assert!(doc.select(A, Some("missing")).is_err());
        doc.delete_profile(A, "default").unwrap();
        assert_eq!(doc.installations[A].selected, None);
    }

    #[test]
    fn mods_are_added_disabled_once_and_updated_without_carrying_consent() {
        let mut doc = ModProfiles::default();
        doc.create_profile(A, "p", "P", 1).unwrap();
        let v1 = record("overlay", "v1", None);
        let v2 = record("overlay", "v2", None);
        doc.add_mod(A, "p", &v1, 2).unwrap();
        assert!(!doc.installations[A].profiles["p"].mods[0].enabled);
        assert!(doc.add_mod(A, "p", &v2, 2).is_err());
        doc.set_enabled(A, "p", "overlay", true, 3).unwrap();
        doc.installations.get_mut(A).unwrap().consent.grant(&v1, 3);
        doc.update_mod(A, "p", &v2, 4).unwrap();
        assert_eq!(doc.installations[A].profiles["p"].mods[0].digest, v2.digest);
        let item = &doc.installations[A].profiles["p"].mods[0];
        assert!(item.enabled && item.digest == v2.digest);
        assert!(!doc.installations[A].consent.granted(&v2));
        assert_eq!(
            doc.referenced_digests(),
            BTreeSet::from([v2.digest.clone()])
        );

        doc.resolve(A, "p", "Shared.INI", Some("overlay"), 5)
            .unwrap();
        assert!(doc.resolve(A, "p", "x.ini", Some("absent"), 5).is_err());
        doc.remove_mod(A, "p", "overlay", 6).unwrap();
        assert!(doc.installations[A].profiles["p"].resolutions.is_empty());
        assert!(doc.referenced_digests().is_empty());
    }

    #[test]
    fn detached_profiles_are_kept_and_moved_only_by_explicit_relocation() {
        let mut doc = ModProfiles::default();
        doc.create_profile(A, "p", "P", 1).unwrap();
        assert!(doc.installations.contains_key(A));

        doc.create_profile(B, "q", "Q", 1).unwrap();
        assert!(
            doc.relocate(A, B).is_err(),
            "never merges into existing profiles"
        );
        doc.delete_profile(B, "q").unwrap();
        doc.relocate(A, B).unwrap();
        assert!(!doc.installations.contains_key(A));
        assert!(doc.installations[B].profiles.contains_key("p"));
        assert!(doc.relocate(A, B).is_err());
    }

    #[test]
    fn analysis_blocks_on_missing_library_versions_and_unconsented_code() {
        let mut doc = ModProfiles::default();
        doc.create_profile(A, "p", "P", 1).unwrap();
        let overlay = record("overlay", "code", None);
        doc.add_mod(A, "p", &overlay, 1).unwrap();
        doc.set_enabled(A, "p", "overlay", true, 1).unwrap();
        let plan = doc.analyse(A, "p", &[], None).unwrap();
        assert!(
            plan.issues.iter().any(
                |issue| matches!(issue, Issue::MissingFromLibrary { id, .. } if id == "overlay")
            )
        );
        let plan = doc
            .analyse(A, "p", std::slice::from_ref(&overlay), None)
            .unwrap();
        assert!(plan.issues.contains(&Issue::CapabilityUnavailable));
        assert!(
            plan.issues
                .iter()
                .any(|issue| matches!(issue, Issue::ConsentRequired { .. }))
        );
        assert!(!plan.deployable());
        doc.installations
            .get_mut(A)
            .unwrap()
            .consent
            .grant(&overlay, 2);
        let plan = doc
            .analyse(A, "p", std::slice::from_ref(&overlay), None)
            .unwrap();
        assert!(
            !plan
                .issues
                .iter()
                .any(|issue| matches!(issue, Issue::ConsentRequired { .. }))
        );
        // Without a reviewed capability nothing is ever deployable.
        assert!(!plan.deployable());
    }

    #[test]
    fn persistence_refuses_newer_malformed_and_inconsistent_documents_unchanged() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join(DOCUMENT);
        assert_eq!(ModProfiles::load(&path).unwrap(), ModProfiles::default());

        let mut doc = ModProfiles::default();
        doc.create_profile(A, "p", "P", 1).unwrap();
        doc.extra.insert("future".into(), serde_json::json!(true));
        doc.save(&path).unwrap();
        let loaded = ModProfiles::load(&path).unwrap();
        assert_eq!(loaded, doc);
        assert_eq!(loaded.extra["future"], serde_json::json!(true));

        for bytes in [
            format!(r#"{{"version":{}}}"#, MOD_PROFILES_VERSION + 1).into_bytes(),
            b"{ not json".to_vec(),
            br#"{"installations":{}}"#.to_vec(),
            br#"{"version":1,"installations":{"bad":{}}}"#.to_vec(),
            format!(r#"{{"version":1,"installations":{{"{A}":{{"selected":"gone"}}}}}}"#).into_bytes(),
            format!(
                r#"{{"version":1,"installations":{{"{A}":{{"profiles":{{"p":{{"name":"P","created":1,"updated":1,"surprise":1}}}}}}}}}}"#
            )
            .into_bytes(),
        ] {
            std::fs::write(&path, &bytes).unwrap();
            assert!(ModProfiles::load(&path).is_err(), "{}", String::from_utf8_lossy(&bytes));
            assert_eq!(std::fs::read(&path).unwrap(), bytes);
        }
    }
}

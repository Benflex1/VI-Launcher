//! Installation records, stored in `state.json`.
//!
//! One record per installation, keyed by a stable [`InstallationId`]. The
//! identifier is derived once, when an installation is first seen (or by the
//! dataset-3 migration), and from then on the record is authoritative:
//! relocation keeps the identifier and changes the stored root.
//!
//! The record owns per-installation settings, executable acceptance and save
//! backup ownership. Nothing is ever written into a runtime folder.
//!
//! Ambiguity rules:
//! - Legacy acceptance and backups that cannot be tied to exactly one
//!   installation stay in [`Unassigned`]. They are never copied to several
//!   installations and never moved to a different executable.
//! - A record whose installation is no longer discovered is *detached*: it is
//!   kept and shown, never deleted automatically.

use crate::adapters::Settings;
use crate::contract::InstallationId;
use crate::registry::Accepted;
use crate::storage;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Relocation {
    pub from: PathBuf,
    pub to: PathBuf,
    pub at: u64,
    /// Whether executable acceptance was kept (same digest) or dropped.
    pub acceptance_kept: bool,
    /// Whether the executable at the new root is byte-identical to a digest
    /// recorded for this installation: its acceptance or, without one, the
    /// reviewed pin. Unknown counts as changed. Records written before this
    /// field existed read as changed.
    #[serde(default)]
    pub executable_identical: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallationRecord {
    pub runtime_id: String,
    pub root: PathBuf,
    pub created: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings: Option<Settings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accepted: Option<Accepted>,
    /// Save backups taken from this installation's profile.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub backups: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub relocations: Vec<Relocation>,
    /// Unknown fields written by a newer launcher are preserved.
    #[serde(flatten)]
    pub extra: BTreeMap<String, serde_json::Value>,
}

impl InstallationRecord {
    pub fn new(runtime_id: &str, root: &Path) -> Self {
        Self {
            runtime_id: runtime_id.to_owned(),
            root: root.to_path_buf(),
            created: storage::now(),
            settings: None,
            accepted: None,
            backups: BTreeSet::new(),
            relocations: vec![],
            extra: BTreeMap::new(),
        }
    }
}

/// Legacy per-runtime data that could not be tied to one installation.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Unassigned {
    /// Executable acceptance by runtime ID, from registry schema 2.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub accepted: BTreeMap<String, Accepted>,
    /// Backups whose source matches no installation, or more than one.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub backups: BTreeSet<String>,
    /// Graphics settings by runtime ID, saved before settings were kept per
    /// installation. The first installation of that runtime found takes them.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub settings: BTreeMap<String, Settings>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Installations {
    pub records: BTreeMap<InstallationId, InstallationRecord>,
    pub unassigned: Unassigned,
}

/// A backup as far as ownership is concerned.
pub struct BackupSource<'a> {
    pub id: &'a str,
    /// Save profile the backup was taken from.
    pub profile: &'a str,
    pub root: Option<&'a Path>,
    /// The launcher's modded state folder (`<data>/mod-state`, canonical).
    /// A backup taken below `<mod-state>/<installation-id>/` belongs to that
    /// installation: modded saves never live inside an installation's root.
    pub mod_state: Option<&'a Path>,
}

/// A discovered installation as reconciliation sees it.
pub struct Discovered<'a> {
    pub runtime_id: &'a str,
    /// Save profile this installation uses.
    pub profile: &'a str,
    pub root: &'a Path,
    /// Lazily computes the current executable digest.
    pub executable: &'a dyn Fn() -> Option<String>,
}

impl Installations {
    pub fn find(&self, runtime_id: &str, root: &Path) -> Option<&InstallationId> {
        self.records
            .iter()
            .find(|(_, record)| record.runtime_id == runtime_id && record.root == root)
            .map(|(id, _)| id)
    }

    /// An identifier for a new record. Normally the derived one; if that is
    /// taken (the original root of a relocated installation reappeared, for
    /// example a copy), a distinct one is derived so data is never shared.
    fn fresh_id(&self, runtime_id: &str, root: &Path) -> InstallationId {
        let mut id = InstallationId::derive(runtime_id, root);
        let mut salt = 1u32;
        while self.records.contains_key(&id) {
            id = InstallationId::derive(
                runtime_id,
                &root.join(format!("\0vi-launcher-duplicate-{salt}")),
            );
            salt += 1;
        }
        id
    }

    /// The installation a backup belongs to: the record that lists it, or
    /// else the one installation whose root contains the profile it was
    /// taken from and whose runtime uses that profile. `profiles` holds the
    /// `(runtime id, save profile)` pairs of the known installations.
    pub fn backup_owner(
        &self,
        backup: &BackupSource,
        profiles: &BTreeSet<(&str, &str)>,
    ) -> Option<InstallationId> {
        if let Some((id, _)) = self
            .records
            .iter()
            .find(|(_, record)| record.backups.contains(backup.id))
        {
            return Some(id.clone());
        }
        match self.containing(backup, profiles).as_slice() {
            [owner] => Some(owner.clone()),
            _ => None,
        }
    }

    /// Records whose root contains the backup's recorded profile and whose
    /// runtime uses that profile. Two descriptors can match one folder, so
    /// the root alone is not enough.
    fn containing(
        &self,
        backup: &BackupSource,
        profiles: &BTreeSet<(&str, &str)>,
    ) -> Vec<InstallationId> {
        let Some(root) = backup.root else {
            return Vec::new();
        };
        if let Some(rest) = backup
            .mod_state
            .and_then(|base| root.strip_prefix(base).ok())
        {
            // `<mod-state>/<installation-id>/<mod profile>/<slot>`: the folder
            // names the owner, if that record still exists.
            return rest
                .components()
                .next()
                .and_then(|first| first.as_os_str().to_str())
                .and_then(|id| InstallationId::parse(id).ok())
                .filter(|id| self.records.contains_key(id))
                .map(|id| vec![id])
                .unwrap_or_default();
        }
        self.records
            .iter()
            .filter(|(_, record)| {
                root.starts_with(&record.root)
                    && profiles.contains(&(record.runtime_id.as_str(), backup.profile))
            })
            .map(|(id, _)| id.clone())
            .collect()
    }

    /// Gives every discovered installation a persisted record and resolves
    /// unambiguous legacy data. Returns the identifier of each discovered
    /// installation in order, and whether the document changed.
    pub fn reconcile(
        &mut self,
        discovered: &[Discovered],
        backups: &[BackupSource],
    ) -> (Vec<InstallationId>, bool) {
        let mut changed = false;
        let mut ids = Vec::with_capacity(discovered.len());
        for item in discovered {
            let id = match self.find(item.runtime_id, item.root) {
                Some(id) => id.clone(),
                None => {
                    let id = self.fresh_id(item.runtime_id, item.root);
                    self.records.insert(
                        id.clone(),
                        InstallationRecord::new(item.runtime_id, item.root),
                    );
                    changed = true;
                    id
                }
            };
            ids.push(id);
        }

        for (item, id) in discovered.iter().zip(&ids) {
            if let Some(record) = self.records.get_mut(id)
                && record.settings.is_none()
                && let Some(settings) = self.unassigned.settings.remove(item.runtime_id)
            {
                record.settings = Some(settings);
                changed = true;
            }
        }

        // Legacy acceptance follows an installation only when it is the one
        // installation of that runtime and its executable is the exact one
        // that was accepted. Otherwise the user accepts again.
        let runtimes: Vec<String> = self.unassigned.accepted.keys().cloned().collect();
        for runtime in runtimes {
            let candidates: Vec<usize> = discovered
                .iter()
                .enumerate()
                .filter(|(_, item)| item.runtime_id == runtime)
                .map(|(index, _)| index)
                .collect();
            let [index] = candidates.as_slice() else {
                continue;
            };
            let accepted = &self.unassigned.accepted[&runtime];
            let record = &self.records[&ids[*index]];
            if record.accepted.is_some()
                || (discovered[*index].executable)().as_deref() != Some(accepted.sha256.as_str())
            {
                continue;
            }
            let accepted = self.unassigned.accepted.remove(&runtime).expect("present");
            if let Some(record) = self.records.get_mut(&ids[*index]) {
                record.accepted = Some(accepted);
            }
            changed = true;
        }

        // A backup belongs to the one installation whose root contains the
        // profile it was taken from and whose runtime uses that profile. Two
        // descriptors can match one folder, so the root alone is not enough.
        // Zero or several matches: unassigned.
        let profiles: BTreeSet<(&str, &str)> = discovered
            .iter()
            .map(|item| (item.runtime_id, item.profile))
            .collect();
        let owned: BTreeSet<String> = self
            .records
            .values()
            .flat_map(|record| record.backups.iter().cloned())
            .collect();
        for backup in backups {
            if owned.contains(backup.id) {
                continue;
            }
            match self.containing(backup, &profiles).as_slice() {
                [owner] => {
                    if let Some(record) = self.records.get_mut(owner) {
                        record.backups.insert(backup.id.to_owned());
                    }
                    self.unassigned.backups.remove(backup.id);
                    changed = true;
                }
                _ => {
                    changed |= self.unassigned.backups.insert(backup.id.to_owned());
                }
            }
        }
        (ids, changed)
    }

    /// Re-associates a detached record with the installation now found at
    /// another root, keeping the detached record's identifier, settings,
    /// backups and history. `current` is the record discovery created for
    /// the new root; it must have no backups or history of its own and is
    /// removed. Acceptance is kept only if the executable at the new root has
    /// exactly the accepted digest. Trust the user gave the new root itself
    /// (an import confirms the safety warning) is carried over when it names
    /// the executable there, so trusting a moved copy never blocks the move.
    /// `acceptance_kept` says whether the installation is still trusted.
    pub fn relocate(
        &mut self,
        detached: &InstallationId,
        current: &InstallationId,
        attached: &BTreeSet<InstallationId>,
        executable: Option<&str>,
        reviewed: Option<&str>,
    ) -> Result<Relocation, String> {
        if detached == current {
            return Err("Choose a different installation to move this one to".into());
        }
        if attached.contains(detached) {
            return Err(
                "That installation is still present at its original folder. A copy cannot take over its identity."
                    .into(),
            );
        }
        if !attached.contains(current) {
            return Err("The new location is not a discovered installation".into());
        }
        let old = self.records.get(detached).ok_or("Unknown installation")?;
        let new = self.records.get(current).ok_or("Unknown installation")?;
        if old.runtime_id != new.runtime_id {
            return Err("Both folders must contain the same runtime".into());
        }
        if !new.backups.is_empty() || !new.relocations.is_empty() {
            return Err(
                "The new location already has its own backups, so it cannot be merged automatically"
                    .into(),
            );
        }
        let trusted_here = new.accepted.clone().filter(|accepted| {
            executable.is_some_and(|actual| same_digest(actual, &accepted.sha256))
        });
        let to = new.root.clone();
        self.records.remove(current);
        let record = self.records.get_mut(detached).expect("checked above");
        let kept = match (&record.accepted, executable) {
            (Some(accepted), Some(actual)) => same_digest(actual, &accepted.sha256),
            (None, _) => true,
            (Some(_), None) => false,
        };
        let identical = match (&record.accepted, executable) {
            (Some(_), Some(_)) => kept,
            (None, Some(actual)) => {
                reviewed.is_some_and(|pin| !pin.is_empty() && same_digest(actual, pin))
            }
            (_, None) => false,
        };
        if !kept || record.accepted.is_none() {
            record.accepted = trusted_here.clone();
        }
        let relocation = Relocation {
            from: record.root.clone(),
            to: to.clone(),
            at: storage::now(),
            acceptance_kept: kept || trusted_here.is_some(),
            executable_identical: identical,
        };
        record.relocations.push(relocation.clone());
        record.root = to;
        Ok(relocation)
    }
}

/// Compares two hex digests, ignoring case and surrounding space.
fn same_digest(actual: &str, expected: &str) -> bool {
    actual.trim().eq_ignore_ascii_case(expected.trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn accepted(sha: &str) -> Accepted {
        Accepted {
            sha256: sha.into(),
            wrapper_sha256: None,
            at: 1,
        }
    }

    fn found<'a>(
        runtime: &'a str,
        root: &'a Path,
        exe: &'a dyn Fn() -> Option<String>,
    ) -> Discovered<'a> {
        Discovered {
            runtime_id: runtime,
            profile: runtime,
            root,
            executable: exe,
        }
    }

    #[test]
    fn a_backup_owner_is_its_record_or_the_one_installation_that_contains_it() {
        let mut document = Installations::default();
        let (a, b) = (Path::new("/srv/games/a"), Path::new("/srv/games/b"));
        let exe = || Some("e".repeat(64));
        let discovered = [found("cnf", a, &exe), found("cnf", b, &exe)];
        let (ids, _) = document.reconcile(&discovered, &[]);
        let profiles = BTreeSet::from([("cnf", "cnf")]);
        let source =
            |id: &'static str, profile: &'static str, root: Option<&'static str>| BackupSource {
                id,
                profile,
                root: root.map(Path::new),
                mod_state: None,
            };
        // Not yet recorded: the single installation containing the root.
        let fresh = source("2-new", "cnf", Some("/srv/games/b/saves"));
        assert_eq!(
            document.backup_owner(&fresh, &profiles),
            Some(ids[1].clone())
        );
        // Outside every installation, or another runtime's profile: none.
        let outside = source("3-out", "cnf", Some("/srv/other/saves"));
        assert_eq!(document.backup_owner(&outside, &profiles), None);
        let foreign = source("4-foreign", "victory", Some("/srv/games/a/saves"));
        assert_eq!(document.backup_owner(&foreign, &profiles), None);
        // A recorded backup keeps its owner, even after the folder moved.
        let recorded = source("1-old", "cnf", Some("/srv/games/a/saves"));
        document.reconcile(&discovered, &[recorded]);
        let moved = source("1-old", "cnf", Some("/srv/elsewhere/saves"));
        assert_eq!(
            document.backup_owner(&moved, &profiles),
            Some(ids[0].clone())
        );
    }

    #[test]
    fn a_modded_backup_belongs_to_the_installation_its_state_folder_names() {
        let mut document = Installations::default();
        let (a, b) = (Path::new("/srv/games/a"), Path::new("/srv/games/b"));
        let exe = || Some("e".repeat(64));
        let discovered = [found("cnf", a, &exe), found("cnf", b, &exe)];
        let (ids, _) = document.reconcile(&discovered, &[]);
        let profiles = BTreeSet::from([("cnf", "cnf")]);
        let base = Path::new("/data/mod-state");
        let saves = |id: &str| base.join(id).join("night/00-saves");
        let (saves_a, saves_b) = (saves(ids[0].as_str()), saves(ids[1].as_str()));
        let unknown = saves("cnf.00000000000000ff");
        fn modded<'a>(id: &'a str, root: &'a Path, base: &'a Path) -> BackupSource<'a> {
            BackupSource {
                id,
                // `<contract profile>-<mod profile>`, never a vanilla profile.
                profile: "cnf-modded-night",
                root: Some(root),
                mod_state: Some(base),
            }
        }
        // The same profile name for two installations, told apart by folder.
        assert_eq!(
            document.backup_owner(&modded("1-a", &saves_a, base), &profiles),
            Some(ids[0].clone())
        );
        assert_eq!(
            document.backup_owner(&modded("2-b", &saves_b, base), &profiles),
            Some(ids[1].clone())
        );
        // A forgotten or unknown installation: no owner, never another one.
        assert_eq!(
            document.backup_owner(&modded("3-gone", &unknown, base), &profiles),
            None
        );
        // Start-up assignment uses the same rule.
        document.reconcile(&discovered, &[modded("2-b", &saves_b, base)]);
        assert!(document.records[&ids[1]].backups.contains("2-b"));
        assert!(!document.records[&ids[0]].backups.contains("2-b"));
    }

    #[test]
    fn identifiers_persist_and_survive_relocation() {
        let mut document = Installations::default();
        let (a, b) = (
            Path::new("/srv/games/example-cnf"),
            Path::new("/srv/games/moved-cnf"),
        );
        let exe = || Some("e".repeat(64));
        let (ids, changed) = document.reconcile(&[found("cnf-v117-amd", a, &exe)], &[]);
        assert!(changed);
        let original = ids[0].clone();
        assert_eq!(original, InstallationId::derive("cnf-v117-amd", a));
        document.records.get_mut(&original).unwrap().accepted = Some(accepted(&"e".repeat(64)));

        // Same root next start: same identifier, no change.
        let (again, changed) = document.reconcile(&[found("cnf-v117-amd", a, &exe)], &[]);
        assert_eq!(again[0], original);
        assert!(!changed);

        // The folder moved: discovery sees a new installation.
        let (moved, _) = document.reconcile(&[found("cnf-v117-amd", b, &exe)], &[]);
        let fresh = moved[0].clone();
        assert_ne!(fresh, original);
        let attached = BTreeSet::from([fresh.clone()]);
        let moved = document
            .relocate(&original, &fresh, &attached, Some(&"e".repeat(64)), None)
            .unwrap();
        assert!(moved.acceptance_kept && moved.executable_identical);
        assert!(!document.records.contains_key(&fresh));
        let record = &document.records[&original];
        assert_eq!(record.root, b);
        assert_eq!(record.relocations[0].from, a);
        // Discovery at the new root now resolves to the original identifier.
        let (after, _) = document.reconcile(&[found("cnf-v117-amd", b, &exe)], &[]);
        assert_eq!(after[0], original);
    }

    #[test]
    fn relocation_refuses_copies_and_never_transfers_acceptance_to_other_bytes() {
        let mut document = Installations::default();
        let (a, b) = (Path::new("/srv/games/a"), Path::new("/srv/games/b"));
        let exe = || Some("e".repeat(64));
        let (ids, _) = document.reconcile(&[found("cnf", a, &exe), found("cnf", b, &exe)], &[]);
        document.records.get_mut(&ids[0]).unwrap().accepted = Some(accepted(&"e".repeat(64)));
        // Both still present: moving A onto B would let a copy take A's identity.
        let both = BTreeSet::from([ids[0].clone(), ids[1].clone()]);
        assert!(
            document
                .relocate(&ids[0], &ids[1], &both, None, None)
                .is_err()
        );

        // A is gone, B has a different executable: identity moves, acceptance does not.
        let only_b = BTreeSet::from([ids[1].clone()]);
        let moved = document
            .relocate(&ids[0], &ids[1], &only_b, Some(&"f".repeat(64)), None)
            .unwrap();
        assert!(!moved.acceptance_kept && !moved.executable_identical);
        assert!(document.records[&ids[0]].accepted.is_none());
        assert!(!document.records[&ids[0]].relocations[0].acceptance_kept);
    }

    /// Issue #12: importing a moved copy trusts it (the safety warning), and
    /// that trust must not block moving the original's identity onto it. The
    /// copy's own trust is carried over for exactly its executable; backups
    /// at the new location still refuse the merge.
    #[test]
    fn trust_given_to_the_new_location_moves_with_it() {
        let (a, b) = (Path::new("/srv/games/a"), Path::new("/srv/games/b"));
        let new_exe = "f".repeat(64);
        for (old_trust, new_trust, expected) in [
            // Changed executable: the old trust goes, the copy's own stays.
            (
                Some("e".repeat(64)),
                Some(new_exe.clone()),
                Some(new_exe.clone()),
            ),
            // Never trusted before the move: the copy's own trust stays.
            (None, Some(new_exe.clone()), Some(new_exe.clone())),
            // Trust given for other bytes than those now there is not carried.
            (None, Some("0".repeat(64)), None),
        ] {
            let mut document = Installations::default();
            let (ids, _) = document.reconcile(&[found("cnf", a, &|| None)], &[]);
            let (moved, _) = document.reconcile(&[found("cnf", b, &|| None)], &[]);
            document.records.get_mut(&ids[0]).unwrap().accepted =
                old_trust.as_deref().map(accepted);
            document.records.get_mut(&moved[0]).unwrap().accepted =
                new_trust.as_deref().map(accepted);
            let relocation = document
                .relocate(
                    &ids[0],
                    &moved[0],
                    &BTreeSet::from([moved[0].clone()]),
                    Some(&new_exe),
                    None,
                )
                .unwrap();
            let trust = document.records[&ids[0]]
                .accepted
                .as_ref()
                .map(|item| item.sha256.clone());
            assert_eq!(trust, expected);
            assert_eq!(
                relocation.acceptance_kept,
                old_trust.is_none() || expected.is_some()
            );
            assert!(!relocation.executable_identical);
            assert!(!document.records.contains_key(&moved[0]));
        }

        let mut document = Installations::default();
        let (ids, _) = document.reconcile(&[found("cnf", a, &|| None)], &[]);
        let (moved, _) = document.reconcile(&[found("cnf", b, &|| None)], &[]);
        document
            .records
            .get_mut(&moved[0])
            .unwrap()
            .backups
            .insert("backup".into());
        let error = document
            .relocate(
                &ids[0],
                &moved[0],
                &BTreeSet::from([moved[0].clone()]),
                Some(&new_exe),
                None,
            )
            .unwrap_err();
        assert!(error.contains("own backups"), "{error}");
    }

    #[test]
    fn relocation_reports_executable_continuity_without_acceptance() {
        let (a, b) = (Path::new("/srv/games/a"), Path::new("/srv/games/b"));
        let exe = || None;
        let pin = "d".repeat(64);
        // (executable at the new root, reviewed pin, identical?)
        let cases = [
            (Some("d".repeat(64)), Some(pin.as_str()), true),
            (Some("c".repeat(64)), Some(pin.as_str()), false),
            // No acceptance and no pin: nothing proves the bytes are the same.
            (Some("d".repeat(64)), None, false),
            (Some("d".repeat(64)), Some(""), false),
            (None, Some(pin.as_str()), false),
        ];
        for (executable, reviewed, identical) in cases {
            let mut document = Installations::default();
            let (ids, _) = document.reconcile(&[found("cnf", a, &exe)], &[]);
            let (moved, _) = document.reconcile(&[found("cnf", b, &exe)], &[]);
            let relocation = document
                .relocate(
                    &ids[0],
                    &moved[0],
                    &BTreeSet::from([moved[0].clone()]),
                    executable.as_deref(),
                    reviewed,
                )
                .unwrap();
            // Nothing was accepted, so nothing was dropped either.
            assert!(relocation.acceptance_kept);
            assert_eq!(relocation.executable_identical, identical, "{reviewed:?}");
        }
        // Records written before the field existed read as changed.
        let old: Relocation =
            serde_json::from_str(r#"{"from":"/a","to":"/b","at":1,"acceptanceKept":true}"#)
                .unwrap();
        assert!(!old.executable_identical);
    }

    #[test]
    fn a_reappearing_original_root_gets_a_new_identifier() {
        let mut document = Installations::default();
        let (a, b) = (Path::new("/srv/games/a"), Path::new("/srv/games/b"));
        let exe = || None;
        let (ids, _) = document.reconcile(&[found("cnf", a, &exe)], &[]);
        let (moved, _) = document.reconcile(&[found("cnf", b, &exe)], &[]);
        document
            .relocate(
                &ids[0],
                &moved[0],
                &BTreeSet::from([moved[0].clone()]),
                None,
                None,
            )
            .unwrap();
        // A copy now appears at the original root.
        let (both, _) = document.reconcile(&[found("cnf", a, &exe), found("cnf", b, &exe)], &[]);
        assert_eq!(both[1], ids[0]);
        assert_ne!(both[0], ids[0]);
    }

    #[test]
    fn legacy_acceptance_is_claimed_only_by_the_single_matching_installation() {
        let digest = "e".repeat(64);
        let matching = || Some("e".repeat(64));
        let other = || Some("f".repeat(64));
        let (a, b) = (Path::new("/srv/games/a"), Path::new("/srv/games/b"));

        // Two installations of the runtime: ambiguous, nothing is claimed.
        let mut document = Installations::default();
        document
            .unassigned
            .accepted
            .insert("cnf".into(), accepted(&digest));
        let (ids, _) = document.reconcile(
            &[found("cnf", a, &matching), found("cnf", b, &matching)],
            &[],
        );
        assert!(ids.iter().all(|id| document.records[id].accepted.is_none()));
        assert!(document.unassigned.accepted.contains_key("cnf"));

        // One installation with different executable bytes: not claimed.
        let mut document = Installations::default();
        document
            .unassigned
            .accepted
            .insert("cnf".into(), accepted(&digest));
        let (ids, _) = document.reconcile(&[found("cnf", a, &other)], &[]);
        assert!(document.records[&ids[0]].accepted.is_none());

        // One installation with the accepted executable: claimed once.
        let (ids, changed) = document.reconcile(&[found("cnf", a, &matching)], &[]);
        assert!(changed);
        assert_eq!(
            document.records[&ids[0]].accepted.as_ref().unwrap().sha256,
            digest
        );
        assert!(document.unassigned.accepted.is_empty());
    }

    #[test]
    fn backups_have_at_most_one_owner() {
        let mut document = Installations::default();
        let (a, nested) = (Path::new("/srv/games/a"), Path::new("/srv/games/a/inner"));
        let b = Path::new("/srv/games/b");
        let exe = || None;
        let save_a = Path::new("/srv/games/b/saves/profile");
        let save_nested = Path::new("/srv/games/a/inner/saves");
        let backups = [
            BackupSource {
                id: "1-b",
                profile: "cnf",
                root: Some(save_a),
                mod_state: None,
            },
            BackupSource {
                id: "2-nested",
                profile: "cnf",
                root: Some(save_nested),
                mod_state: None,
            },
            BackupSource {
                id: "3-legacy",
                profile: "cnf",
                root: None,
                mod_state: None,
            },
        ];
        let (ids, _) = document.reconcile(
            &[
                found("cnf", a, &exe),
                found("cnf", nested, &exe),
                found("cnf", b, &exe),
            ],
            &backups,
        );
        assert_eq!(
            document.records[&ids[2]].backups,
            BTreeSet::from(["1-b".to_owned()])
        );
        // Under two roots, or without a recorded source: shared, not duplicated.
        assert!(document.records[&ids[0]].backups.is_empty());
        assert!(document.records[&ids[1]].backups.is_empty());
        assert_eq!(
            document.unassigned.backups,
            BTreeSet::from(["2-nested".to_owned(), "3-legacy".to_owned()])
        );
        // Ownership is stable on the next pass.
        let (_, changed) = document.reconcile(
            &[
                found("cnf", a, &exe),
                found("cnf", nested, &exe),
                found("cnf", b, &exe),
            ],
            &backups,
        );
        assert!(!changed);
    }

    #[test]
    fn a_backup_belongs_only_to_a_runtime_that_uses_its_profile() {
        // Two descriptors can match the same folder. The save profile a
        // backup was taken from decides which of them owns it, and the owner
        // keeps it after it moves away from the shared folder.
        let mut document = Installations::default();
        let (shared, moved) = (Path::new("/srv/games/a"), Path::new("/srv/games/a2"));
        let exe = || None;
        let saves = Path::new("/srv/games/a/saves");
        let backups = [
            BackupSource {
                id: "1-alpha",
                profile: "alpha",
                root: Some(saves),
                mod_state: None,
            },
            BackupSource {
                id: "2-unknown",
                profile: "retired",
                root: Some(saves),
                mod_state: None,
            },
        ];
        let (ids, _) = document.reconcile(
            &[found("alpha", shared, &exe), found("other", shared, &exe)],
            &backups,
        );
        assert_eq!(
            document.records[&ids[0]].backups,
            BTreeSet::from(["1-alpha".to_owned()])
        );
        assert!(document.records[&ids[1]].backups.is_empty());
        assert_eq!(
            document.unassigned.backups,
            BTreeSet::from(["2-unknown".to_owned()])
        );

        // alpha moves; the other runtime's record stays at the shared folder.
        let (moved_ids, _) = document.reconcile(
            &[found("alpha", moved, &exe), found("other", shared, &exe)],
            &backups,
        );
        let attached: BTreeSet<_> = moved_ids.iter().cloned().collect();
        document
            .relocate(&ids[0], &moved_ids[0], &attached, None, None)
            .unwrap();
        document.reconcile(
            &[found("alpha", moved, &exe), found("other", shared, &exe)],
            &backups,
        );
        assert_eq!(
            document.records[&ids[0]].backups,
            BTreeSet::from(["1-alpha".to_owned()])
        );
        assert!(document.records[&ids[1]].backups.is_empty());
        assert!(document.unassigned.backups.contains("2-unknown"));
    }
}

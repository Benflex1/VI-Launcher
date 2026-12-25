//! Digest-bound execution consent (M02/M06).
//!
//! Every supported mod format is native code, so a mod version may only be
//! deployed for a modded session after the user explicitly agreed to run that
//! exact code. A grant is bound to a [`consent_identity`], which covers:
//!
//! - the library record's mod ID and display name (what the user was shown),
//! - the content digest (every file path, size and byte, including
//!   `vi-mod.json`),
//! - each code file's path, SHA-256 and PE machine, listed explicitly so the
//!   dialog and the grant name the same files, and
//! - the security-relevant manifest declarations: ID, name, version, authors,
//!   homepage, required and conflicting mods and declared runtimes.
//!
//! Any change to these produces a different identity, so an existing grant no
//! longer applies: consent is revoked by construction when content or
//! relevant metadata changes. Grants are stored per installation (in the mod
//! profile document), so consenting for one installation never consents for
//! another.

use super::library::ModRecord;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

const CONSENT_DOMAIN: &[u8] = b"vi-launcher/mod-consent/v1\0";

/// The canonical statement a user consents to. Serialized with a stable field
/// order and hashed; also returned to the frontend for the consent dialog.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConsentSubject {
    pub mod_id: String,
    pub name: String,
    pub digest: String,
    pub code_files: Vec<CodeFile>,
    pub declared: Option<Declared>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeFile {
    pub path: String,
    pub sha256: String,
    /// PE machine field, when the file is a PE image.
    pub machine: Option<u16>,
}

/// Manifest declarations that affect what the user believes they are running.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Declared {
    pub id: String,
    pub name: String,
    pub version: Option<String>,
    pub authors: Vec<String>,
    pub homepage: Option<String>,
    pub requires: Vec<String>,
    pub conflicts: Vec<String>,
    pub runtimes: Vec<(String, Vec<String>)>,
}

impl ConsentSubject {
    pub fn of(record: &ModRecord) -> Self {
        let mut code_files: Vec<CodeFile> = record
            .code_files()
            .map(|file| CodeFile {
                path: file.path.clone(),
                sha256: file.sha256.clone(),
                machine: file.pe.map(|pe| pe.machine),
            })
            .collect();
        code_files.sort_by(|a, b| a.path.as_bytes().cmp(b.path.as_bytes()));
        let declared = record.manifest.as_ref().map(|manifest| Declared {
            id: manifest.id.clone(),
            name: manifest.name.clone(),
            version: manifest.version.clone(),
            authors: manifest.authors.clone(),
            homepage: manifest.homepage.clone(),
            requires: manifest.requires.clone(),
            conflicts: manifest.conflicts.clone(),
            runtimes: manifest
                .runtimes
                .iter()
                .map(|target| {
                    (
                        serde_json::to_value(target.family)
                            .ok()
                            .and_then(|value| value.as_str().map(str::to_owned))
                            .unwrap_or_default(),
                        target.releases.clone(),
                    )
                })
                .collect(),
        });
        Self {
            mod_id: record.id.clone(),
            name: record.name.clone(),
            digest: record.digest.clone(),
            code_files,
            declared,
        }
    }

    /// Whether running this version executes code at all.
    pub fn runs_code(&self) -> bool {
        !self.code_files.is_empty()
    }

    pub fn identity(&self) -> String {
        let canonical = serde_json::to_vec(self).expect("consent subject serializes");
        let mut sha = Sha256::new();
        sha.update(CONSENT_DOMAIN);
        sha.update(canonical);
        format!("{:x}", sha.finalize())
    }
}

/// The identity a grant must match for this record.
pub fn consent_identity(record: &ModRecord) -> String {
    ConsentSubject::of(record).identity()
}

/// One recorded agreement to run one mod version's code.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConsentGrant {
    pub mod_id: String,
    pub digest: String,
    /// Code files listed in the dialog, for later review.
    pub code_files: Vec<String>,
    pub granted_at: u64,
}

/// Consent state of one record for one installation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ConsentState {
    /// The version contains no code files.
    NotRequired,
    Granted,
    /// Never granted for this mod.
    Required,
    /// A grant exists for another version or for different metadata of this
    /// mod; it does not carry over.
    ChangedSinceConsent,
}

/// Grants for one installation, keyed by consent identity.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ConsentLedger(pub BTreeMap<String, ConsentGrant>);

impl ConsentLedger {
    pub fn grant(&mut self, record: &ModRecord, now: u64) -> String {
        let subject = ConsentSubject::of(record);
        let identity = subject.identity();
        self.0.insert(
            identity.clone(),
            ConsentGrant {
                mod_id: record.id.clone(),
                digest: record.digest.clone(),
                code_files: subject.code_files.into_iter().map(|f| f.path).collect(),
                granted_at: now,
            },
        );
        identity
    }

    pub fn state(&self, record: &ModRecord) -> ConsentState {
        let subject = ConsentSubject::of(record);
        if !subject.runs_code() {
            return ConsentState::NotRequired;
        }
        let identity = subject.identity();
        match self.0.get(&identity) {
            Some(grant) if grant.mod_id == record.id && grant.digest == record.digest => {
                ConsentState::Granted
            }
            _ if self.0.values().any(|grant| grant.mod_id == record.id) => {
                ConsentState::ChangedSinceConsent
            }
            _ => ConsentState::Required,
        }
    }

    pub fn granted(&self, record: &ModRecord) -> bool {
        matches!(
            self.state(record),
            ConsentState::Granted | ConsentState::NotRequired
        )
    }

    /// Withdraws every grant for one mod.
    pub fn revoke_mod(&mut self, mod_id: &str) -> usize {
        let before = self.0.len();
        self.0.retain(|_, grant| grant.mod_id != mod_id);
        before - self.0.len()
    }

    /// Drops grants that no current library record matches (content or
    /// metadata changed, or the version was removed). Returns how many.
    pub fn prune(&mut self, records: &[ModRecord]) -> usize {
        let current: BTreeSet<String> = records.iter().map(consent_identity).collect();
        let before = self.0.len();
        self.0.retain(|identity, _| current.contains(identity));
        before - self.0.len()
    }

    pub fn problems(&self) -> Vec<String> {
        let mut problems = vec![];
        for (identity, grant) in &self.0 {
            if !super::domain::valid_digest(identity)
                || !super::domain::valid_digest(&grant.digest)
                || !super::domain::valid_id(&grant.mod_id)
            {
                problems.push(format!("invalid consent grant for '{}'", grant.mod_id));
            }
        }
        problems
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::mods::domain::{FileClass, ModManifest, PeInfo, ScannedFile, content_digest};
    use crate::mods::library::{RECORD_SCHEMA, Source, SourceKind};

    pub(crate) fn record(id: &str, plugin_bytes: &str, manifest: Option<ModManifest>) -> ModRecord {
        let files = vec![
            ScannedFile {
                path: format!("{id}.asi"),
                size: plugin_bytes.len() as u64,
                sha256: format!("{:x}", Sha256::digest(plugin_bytes.as_bytes())),
                class: FileClass::NativePlugin,
                pe: Some(PeInfo {
                    machine: crate::mods::domain::MACHINE_X64,
                    pe32_plus: true,
                    dll: true,
                }),
                elf: None,
            },
            ScannedFile {
                path: "readme.txt".into(),
                size: 1,
                sha256: "0".repeat(64),
                class: FileClass::Data,
                pe: None,
                elf: None,
            },
        ];
        ModRecord {
            schema: RECORD_SCHEMA,
            id: id.into(),
            digest: content_digest(&files),
            name: id.into(),
            version: None,
            source: Source {
                kind: SourceKind::Folder,
                name: id.into(),
                asset: None,
            },
            imported_at: 1,
            total_bytes: 2,
            files,
            manifest,
            settings: vec![],
        }
    }

    fn manifest(id: &str) -> ModManifest {
        crate::mods::domain::parse_manifest(
            format!(r#"{{"schema":1,"id":"{id}","name":"Overlay","version":"1.0","homepage":"https://example.org"}}"#)
                .as_bytes(),
        )
        .unwrap()
    }

    #[test]
    fn consent_is_bound_to_content_and_revoked_when_it_changes() {
        let mut ledger = ConsentLedger::default();
        let original = record("overlay", "code v1", None);
        assert_eq!(ledger.state(&original), ConsentState::Required);
        ledger.grant(&original, 10);
        assert_eq!(ledger.state(&original), ConsentState::Granted);
        assert!(ledger.granted(&original));

        let updated = record("overlay", "code v2", None);
        assert_ne!(updated.digest, original.digest);
        assert_eq!(ledger.state(&updated), ConsentState::ChangedSinceConsent);
        assert!(!ledger.granted(&updated));

        // Pruning against the current library drops the stale grant.
        assert_eq!(ledger.prune(std::slice::from_ref(&updated)), 1);
        assert_eq!(ledger.state(&updated), ConsentState::Required);
    }

    #[test]
    fn security_relevant_metadata_is_part_of_the_identity() {
        let base = record("overlay", "code", Some(manifest("overlay")));
        let identity = consent_identity(&base);
        let mut renamed = base.clone();
        renamed.name = "Something else".into();
        assert_ne!(consent_identity(&renamed), identity);
        let mut other_id = base.clone();
        other_id.id = "overlay2".into();
        assert_ne!(consent_identity(&other_id), identity);
        let mut declared = base.clone();
        declared.manifest.as_mut().unwrap().homepage = Some("https://evil.example".into());
        assert_ne!(consent_identity(&declared), identity);
        let mut requires = base.clone();
        requires.manifest.as_mut().unwrap().requires = vec!["helper".into()];
        assert_ne!(consent_identity(&requires), identity);
        // Not security relevant: the import time and source name.
        let mut reimported = base.clone();
        reimported.imported_at = 99;
        reimported.source.name = "copy".into();
        assert_eq!(consent_identity(&reimported), identity);

        let mut ledger = ConsentLedger::default();
        ledger.grant(&base, 1);
        assert_eq!(ledger.state(&renamed), ConsentState::ChangedSinceConsent);
        assert_eq!(ledger.state(&declared), ConsentState::ChangedSinceConsent);
    }

    #[test]
    fn data_only_versions_need_no_consent_and_grants_are_per_mod() {
        let mut data_only = record("textures", "x", None);
        data_only.files.retain(|file| file.class == FileClass::Data);
        data_only.digest = content_digest(&data_only.files);
        let ledger = ConsentLedger::default();
        assert_eq!(ledger.state(&data_only), ConsentState::NotRequired);

        let mut ledger = ConsentLedger::default();
        let a = record("a", "a", None);
        let b = record("b", "b", None);
        ledger.grant(&a, 1);
        assert_eq!(ledger.state(&b), ConsentState::Required);
        assert_eq!(ledger.revoke_mod("a"), 1);
        assert_eq!(ledger.state(&a), ConsentState::Required);
        assert!(ledger.problems().is_empty());
    }

    #[test]
    fn the_subject_lists_every_code_file_for_the_dialog() {
        let subject = ConsentSubject::of(&record("overlay", "code", None));
        assert_eq!(subject.code_files.len(), 1);
        assert_eq!(subject.code_files[0].path, "overlay.asi");
        assert_eq!(subject.code_files[0].machine, Some(0x8664));
        let json = serde_json::to_value(&subject).unwrap();
        assert_eq!(json["codeFiles"][0]["path"], "overlay.asi");
    }
}

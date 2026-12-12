//! Write-ahead journal for runtime imports.
//!
//! A runtime import changes four documents: `host.json` (the registered root),
//! the descriptor copy, `installations.json` (the persisted installation record
//! discovery creates) and `registry.json` (the active installation). The in-process rollback in `Engine` only covers a failure
//! that is observed. If the process is killed between two writes, the next
//! start must still be able to return to the previous configuration.
//!
//! Before the first write the import writes this journal atomically. It holds
//! the previous bytes of the host, installations and registry documents and the identity of
//! the descriptor copy. A completed import removes the journal. A journal found
//! at startup means the previous process did not finish: the previous documents
//! are restored, the descriptor is removed when it is still the exact copy this
//! import created, and the journal is cleared. A recovery that cannot restore a
//! document fails closed and leaves the journal in place, because starting with
//! a half-imported configuration is worse than refusing to start.

use crate::storage;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::io;
use std::path::Path;

pub const DOCUMENT: &str = "import-journal.json";
/// Version 2 adds the `installations.json` snapshot. Version 1 journals, written
/// before installation records existed, are still recovered.
const VERSION: u32 = 2;
const MAX_JOURNAL_BYTES: u64 = 16 * 1024 * 1024;

/// Previous contents of a document. `before: None` means it did not exist.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileSnapshot {
    pub before: Option<Vec<u8>>,
}

/// The descriptor copy an import may create. `created: false` means an
/// identical descriptor already existed and must never be removed.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DescriptorRecord {
    pub name: String,
    pub digest: String,
    pub created: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Journal {
    pub version: u32,
    pub started: u64,
    pub root_changed: bool,
    /// Captured when the import may change the host document.
    pub host: Option<FileSnapshot>,
    /// Captured whenever the import may change the active-installation pointer.
    pub registry: Option<FileSnapshot>,
    /// Captured whenever discovery may add an installation record.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installations: Option<FileSnapshot>,
    pub descriptor: Option<DescriptorRecord>,
}

impl Journal {
    pub fn new(root_changed: bool) -> Self {
        Self {
            version: VERSION,
            started: storage::now(),
            root_changed,
            host: None,
            registry: None,
            installations: None,
            descriptor: None,
        }
    }
}

pub fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// Atomically writes the journal before any import mutation.
pub fn write(data: &Path, journal: &Journal) -> Result<(), String> {
    if journal.version != VERSION {
        return Err("Unsupported import journal version".into());
    }
    let path = data.join(DOCUMENT);
    storage::private_dir(data).map_err(|error| {
        format!(
            "Cannot prepare the import transaction journal in {}: {error}. Nothing was changed.",
            data.display()
        )
    })?;
    storage::write_json(&path, journal).map_err(|error| {
        format!(
            "Cannot write the import transaction journal {}: {error}. Nothing was changed.",
            path.display()
        )
    })
}

/// Removes the journal after a completed import or a complete rollback.
pub fn clear(data: &Path) -> Result<(), String> {
    let path = data.join(DOCUMENT);
    match fs::remove_file(&path) {
        Ok(()) => {
            if let Ok(directory) = fs::File::open(data) {
                let _ = directory.sync_all();
            }
            Ok(())
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!(
            "Cannot clear the import transaction journal {}: {error}",
            path.display()
        )),
    }
}

/// Restores a document from a snapshot with the same atomic writer used for
/// every other configuration document.
fn restore(path: &Path, snapshot: &FileSnapshot) -> io::Result<()> {
    match &snapshot.before {
        Some(bytes) => {
            if let Some(parent) = path.parent() {
                crate::storage::private_dir(parent)?;
            }
            storage::write_bytes(path, bytes)
        }
        None => match fs::remove_file(path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        },
    }
}

/// Recovers an import that did not finish. Returns a user-facing notice when a
/// journal was found and recovered. Fails closed if any document cannot be
/// restored, leaving the journal for a later attempt.
pub fn recover(config: &Path, data: &Path) -> Result<Option<String>, String> {
    let path = data.join(DOCUMENT);
    let bytes = match fs::metadata(&path) {
        Ok(metadata) if metadata.is_file() && metadata.len() <= MAX_JOURNAL_BYTES => {
            fs::read(&path).map_err(|error| {
                format!(
                    "Cannot read the interrupted import journal {}: {error}. Startup stopped so a half-finished import is not used. Restore or remove that file, or restore your launcher data from a backup.",
                    path.display()
                )
            })?
        }
        Ok(_) => {
            return Err(format!(
                "The interrupted import journal {} is not a regular file. Startup stopped without changing it.",
                path.display()
            ));
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(format!(
                "Cannot open the interrupted import journal {}: {error}. Startup stopped.",
                path.display()
            ));
        }
    };
    let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(|error| {
        format!(
            "The interrupted import journal {} is not valid ({error}). Startup stopped without changing it. Restore your launcher data from a backup, or inspect that file.",
            path.display()
        )
    })?;
    let version = value
        .get("version")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or_default();
    if version > u64::from(VERSION) {
        return Err(format!(
            "The interrupted import journal {} uses version {version}; this launcher supports up to {VERSION}. Update VI Launcher. The file was not changed.",
            path.display()
        ));
    }
    if version == 0 {
        return Err(format!(
            "The interrupted import journal {} has no version. Startup stopped without changing it.",
            path.display()
        ));
    }
    let journal: Journal = serde_json::from_value(value).map_err(|error| {
        format!(
            "The interrupted import journal {} is incomplete ({error}). Startup stopped without changing it.",
            path.display()
        )
    })?;

    let mut problems = Vec::new();
    let mut notes = Vec::new();
    let host_path = config.join(crate::paths::HOST_CONFIG);
    let registry_path = data.join("registry.json");
    let installations_path = data.join(crate::installations::INSTALLATIONS);
    if journal.root_changed {
        match journal.host.as_ref() {
            Some(snapshot) => {
                if let Err(error) = restore(&host_path, snapshot) {
                    problems.push(format!("{}: {error}", host_path.display()));
                }
            }
            None => notes.push(format!(
                "{} was not captured and was left unchanged",
                host_path.display()
            )),
        }
    }
    match journal.registry.as_ref() {
        Some(snapshot) => {
            if let Err(error) = restore(&registry_path, snapshot) {
                problems.push(format!("{}: {error}", registry_path.display()));
            }
        }
        None => notes.push(format!(
            "{} was not captured and was left unchanged",
            registry_path.display()
        )),
    }
    // A version 1 journal predates installation records and has nothing to
    // restore here; a version 2 journal always captures them.
    match journal.installations.as_ref() {
        Some(snapshot) => {
            if let Err(error) = restore(&installations_path, snapshot) {
                problems.push(format!("{}: {error}", installations_path.display()));
            }
        }
        None if journal.version >= 2 => notes.push(format!(
            "{} was not captured and was left unchanged",
            installations_path.display()
        )),
        None => {}
    }
    if let Some(descriptor) = &journal.descriptor
        && descriptor.created
    {
        if !storage::id(&descriptor.name) {
            problems.push(format!(
                "the descriptor name {:?} is not a valid runtime ID",
                descriptor.name
            ));
        } else {
            let target = config
                .join("runtimes")
                .join(format!("{}.json", descriptor.name));
            match fs::symlink_metadata(&target) {
                Ok(metadata) if metadata.is_file() => match fs::read(&target) {
                    Ok(current) if digest(&current) == descriptor.digest => {
                        if let Err(error) = fs::remove_file(&target) {
                            problems.push(format!("{}: {error}", target.display()));
                        }
                    }
                    Ok(_) => notes.push(format!(
                        "{} changed after the interrupted import and was left in place",
                        target.display()
                    )),
                    Err(error) => problems.push(format!("{}: {error}", target.display())),
                },
                Ok(_) => notes.push(format!(
                    "{} is not a regular file and was left in place",
                    target.display()
                )),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => problems.push(format!("{}: {error}", target.display())),
            }
        }
    }

    if !problems.is_empty() {
        return Err(format!(
            "VI Launcher found an interrupted runtime import but could not restore the previous configuration ({}). Startup stopped. The import journal {} was kept so the recovery can be retried; if a file is read-only or owned by another user, fix its permissions. {}",
            problems.join("; "),
            path.display(),
            notes.join("; ")
        ));
    }
    clear(data)?;
    let suffix = if notes.is_empty() {
        String::new()
    } else {
        format!(" {}", notes.join("; "))
    };
    Ok(Some(format!(
        "VI Launcher restored the configuration from before an interrupted runtime import. Import the runtime again if you still want it.{suffix}"
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dirs() -> (tempfile::TempDir, std::path::PathBuf, std::path::PathBuf) {
        let root = tempfile::tempdir().unwrap();
        let config = root.path().join("config");
        let data = root.path().join("data");
        fs::create_dir_all(&config).unwrap();
        fs::create_dir_all(&data).unwrap();
        (root, config, data)
    }

    #[test]
    fn a_finished_import_and_a_complete_rollback_clear_the_journal() {
        let (_root, _config, data) = dirs();
        let mut journal = Journal::new(true);
        journal.host = Some(FileSnapshot { before: None });
        journal.registry = Some(FileSnapshot {
            before: Some(b"old".to_vec()),
        });
        write(&data, &journal).unwrap();
        assert!(data.join(DOCUMENT).is_file());
        clear(&data).unwrap();
        assert!(!data.join(DOCUMENT).exists());
        clear(&data).unwrap();
    }

    #[test]
    fn recovery_restores_documents_and_removes_the_created_descriptor() {
        let (_root, config, data) = dirs();
        fs::create_dir_all(config.join("runtimes")).unwrap();
        let host = config.join(crate::paths::HOST_CONFIG);
        let registry = data.join("registry.json");
        let descriptor = config.join("runtimes/fixture.json");
        let old_descriptor = br#"{"id":"fixture","version":2}"#;
        fs::write(&descriptor, old_descriptor).unwrap();
        fs::write(&host, br#"{"runtimeRoots":["/new"]}"#).unwrap();
        fs::write(&registry, br#"{"active":{"fixture":"/new"}}"#).unwrap();

        let mut journal = Journal::new(true);
        journal.host = Some(FileSnapshot {
            before: Some(br#"{"runtimeRoots":["/old"]}"#.to_vec()),
        });
        journal.registry = Some(FileSnapshot {
            before: Some(br#"{"active":{}}"#.to_vec()),
        });
        journal.descriptor = Some(DescriptorRecord {
            name: "fixture".into(),
            digest: digest(old_descriptor),
            created: true,
        });
        write(&data, &journal).unwrap();

        let notice = recover(&config, &data).unwrap().unwrap();
        assert!(notice.contains("interrupted runtime import"));
        assert_eq!(fs::read(&host).unwrap(), br#"{"runtimeRoots":["/old"]}"#);
        assert_eq!(fs::read(&registry).unwrap(), br#"{"active":{}}"#);
        assert!(!descriptor.exists());
        assert!(!data.join(DOCUMENT).exists());
    }

    #[test]
    fn recovery_restores_absent_documents_and_never_removes_a_shared_descriptor() {
        let (_root, config, data) = dirs();
        fs::create_dir_all(config.join("runtimes")).unwrap();
        let descriptor = config.join("runtimes/shared.json");
        fs::write(&descriptor, b"shared").unwrap();
        fs::write(data.join("registry.json"), b"{}").unwrap();

        let mut journal = Journal::new(true);
        journal.host = Some(FileSnapshot { before: None });
        journal.registry = Some(FileSnapshot { before: None });
        journal.descriptor = Some(DescriptorRecord {
            name: "shared".into(),
            digest: digest(b"shared"),
            created: false,
        });
        write(&data, &journal).unwrap();

        recover(&config, &data).unwrap().unwrap();
        assert!(!config.join(crate::paths::HOST_CONFIG).exists());
        assert!(!data.join("registry.json").exists());
        assert!(descriptor.is_file());
    }

    #[test]
    fn a_descriptor_changed_after_the_interrupted_import_is_left_in_place() {
        let (_root, config, data) = dirs();
        fs::create_dir_all(config.join("runtimes")).unwrap();
        let descriptor = config.join("runtimes/changed.json");
        fs::write(&descriptor, b"changed").unwrap();

        let mut journal = Journal::new(false);
        journal.registry = Some(FileSnapshot { before: None });
        journal.descriptor = Some(DescriptorRecord {
            name: "changed".into(),
            digest: digest(b"original"),
            created: true,
        });
        write(&data, &journal).unwrap();

        let notice = recover(&config, &data).unwrap().unwrap();
        assert!(notice.contains("changed after the interrupted import"));
        assert_eq!(fs::read(&descriptor).unwrap(), b"changed");
        assert!(!data.join(DOCUMENT).exists());
    }

    #[test]
    fn recovery_restores_or_removes_the_installation_records() {
        let (_root, config, data) = dirs();
        let records = data.join(crate::installations::INSTALLATIONS);
        for before in [Some(br#"{"version":1,"records":{}}"#.to_vec()), None] {
            fs::write(&records, br#"{"version":1,"records":{"new":{}}}"#).unwrap();
            let mut journal = Journal::new(false);
            journal.registry = Some(FileSnapshot { before: None });
            journal.installations = Some(FileSnapshot {
                before: before.clone(),
            });
            write(&data, &journal).unwrap();
            let notice = recover(&config, &data).unwrap().unwrap();
            assert!(!notice.contains("not captured"), "{notice}");
            assert_eq!(fs::read(&records).ok(), before);
        }
    }

    #[test]
    fn a_version_1_journal_is_recovered_without_touching_installation_records() {
        let (_root, config, data) = dirs();
        let records = data.join(crate::installations::INSTALLATIONS);
        fs::write(&records, b"records").unwrap();
        fs::write(data.join("registry.json"), b"new").unwrap();
        fs::write(
            data.join(DOCUMENT),
            br#"{"version":1,"started":1,"rootChanged":false,"host":null,"registry":{"before":[111,108,100]},"descriptor":null}"#,
        )
        .unwrap();
        let notice = recover(&config, &data).unwrap().unwrap();
        assert!(!notice.contains("not captured"), "{notice}");
        assert_eq!(fs::read(data.join("registry.json")).unwrap(), b"old");
        assert_eq!(fs::read(&records).unwrap(), b"records");
    }

    #[test]
    fn malformed_newer_and_unwritable_journals_fail_closed() {
        let (_root, config, data) = dirs();
        let path = data.join(DOCUMENT);
        fs::write(&path, b"{ not json").unwrap();
        assert!(recover(&config, &data).is_err());
        assert!(path.is_file());

        fs::write(
            &path,
            format!(r#"{{"version":{},"started":1}}"#, VERSION + 1),
        )
        .unwrap();
        let error = recover(&config, &data).unwrap_err();
        assert!(error.contains("supports up to"), "{error}");
        assert!(path.is_file());
        assert!(recover(&config, &data).is_err());
    }

    #[test]
    fn a_missing_journal_is_a_no_op() {
        let (_root, config, data) = dirs();
        assert!(recover(&config, &data).unwrap().is_none());
    }
}

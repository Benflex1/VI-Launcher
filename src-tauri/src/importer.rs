//! Non-destructive import of a previous VI Launcher data directory.
//!
//! The importer copies, verifies and never moves or deletes anything. It is
//! idempotent: a marker records the source path and a digest of the important
//! source files, and a second run against unchanged data does nothing.
//!
//! Runtime and save files are *not* copied. They stay in their runtime roots,
//! which are recorded in the report. Lock files are not copied either: the
//! lock paths and names are unchanged, so existing coordination keeps working.

use crate::storage;
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::{self, Read};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

const MARKER: &str = "imports/legacy-v1.json";
const MAX_FILES: u64 = 500_000;
const MAX_BYTES: u64 = 64 * 1024 * 1024 * 1024;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub source: String,
    pub target: String,
    pub already_imported: bool,
    pub preferences: bool,
    pub sessions: bool,
    pub registry: bool,
    pub host_config: bool,
    pub backups: u32,
    pub traces: u32,
    pub logs: u32,
    pub reports: u32,
    pub skipped_existing: Vec<String>,
    pub runtime_roots: Vec<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Marker {
    source: String,
    digest: String,
    at: u64,
}

#[derive(Default)]
struct Copied {
    backups: u32,
    traces: u32,
    logs: u32,
    reports: u32,
}

/// Detects a previous data directory that is different from the active one.
/// The historical location is `~/.local/share/vi-launcher`; on a default
/// Linux install that equals the active data directory and is not "legacy".
pub fn detect_legacy_data(home: &Path, current_data: &Path) -> Option<PathBuf> {
    let candidate = home.join(".local/share/vi-launcher");
    let canonical_current =
        fs::canonicalize(current_data).unwrap_or_else(|_| current_data.to_path_buf());
    let canonical_candidate = fs::canonicalize(&candidate).unwrap_or_else(|_| candidate.clone());
    if candidate.is_dir() && canonical_candidate != canonical_current {
        Some(candidate)
    } else {
        None
    }
}

pub fn import(
    source_data: &Path,
    target_data: &Path,
    source_config: &Path,
    target_config: &Path,
    runtime_roots: &[PathBuf],
) -> Result<Report, String> {
    let source = fs::canonicalize(source_data)
        .map_err(|error| format!("Cannot open {}: {error}", source_data.display()))?;
    fs::create_dir_all(target_data).map_err(|error| error.to_string())?;
    let target = fs::canonicalize(target_data).map_err(|error| error.to_string())?;
    let mut report = Report {
        source: source.display().to_string(),
        target: target.display().to_string(),
        already_imported: false,
        preferences: false,
        sessions: false,
        registry: false,
        host_config: false,
        backups: 0,
        traces: 0,
        logs: 0,
        reports: 0,
        skipped_existing: vec![],
        runtime_roots: runtime_roots
            .iter()
            .map(|root| root.display().to_string())
            .collect(),
    };
    if source == target {
        report.already_imported = true;
        return Ok(report);
    }
    let digest = source_digest(&source)?;
    let marker_path = target.join(MARKER);
    if let Ok(marker) = storage::json::<Marker>(&marker_path)
        && marker.source == report.source
        && marker.digest == digest
    {
        report.already_imported = true;
        return Ok(report);
    }

    let mut copied = Copied::default();
    report.preferences = copy_file_if_absent(
        &source.join("preferences.json"),
        &target.join("preferences.json"),
        &mut report.skipped_existing,
    )?;
    report.sessions = copy_file_if_absent(
        &source.join("sessions.json"),
        &target.join("sessions.json"),
        &mut report.skipped_existing,
    )?;
    report.registry = copy_file_if_absent(
        &source.join("registry.json"),
        &target.join("registry.json"),
        &mut report.skipped_existing,
    )?;
    copy_file_if_absent(
        &source.join("recordings.json"),
        &target.join("recordings.json"),
        &mut report.skipped_existing,
    )?;

    // Per-session traces and logs referenced by the history.
    for (prefix, suffix, counter) in [("trace-", ".json", 0), ("log-", ".txt", 1)] {
        for entry in fs::read_dir(&source).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !entry.file_type().is_ok_and(|kind| kind.is_file())
                || !name.starts_with(prefix)
                || !name.ends_with(suffix)
                || !storage::id(&name[prefix.len()..name.len() - suffix.len()])
            {
                continue;
            }
            if copy_file_if_absent(
                &entry.path(),
                &target.join(&name),
                &mut report.skipped_existing,
            )? {
                if counter == 0 {
                    copied.traces += 1;
                } else {
                    copied.logs += 1;
                }
            }
        }
    }

    // Exported reports.
    let reports = source.join("reports");
    if let Ok(entries) = fs::read_dir(&reports) {
        for entry in entries.flatten().take(10_000) {
            if !entry.file_type().is_ok_and(|kind| kind.is_file()) {
                continue;
            }
            let name = entry.file_name();
            if copy_file_if_absent(
                &entry.path(),
                &target.join("reports").join(&name),
                &mut report.skipped_existing,
            )? {
                copied.reports += 1;
            }
        }
    }

    // Save backups are copied as whole trees and verified afterwards.
    let backups = source.join("backups");
    if let Ok(entries) = fs::read_dir(&backups) {
        for entry in entries.flatten().take(10_000) {
            let name = entry.file_name();
            let text = name.to_string_lossy();
            if !entry.file_type().is_ok_and(|kind| kind.is_dir()) || !storage::id(&text) {
                continue;
            }
            let destination = target.join("backups").join(&name);
            if fs::symlink_metadata(&destination).is_ok() {
                report.skipped_existing.push(format!("backups/{text}"));
                continue;
            }
            storage::private_dir(&destination).map_err(|error| error.to_string())?;
            let (mut files, mut bytes) = (0, 0);
            copy_tree(&entry.path(), &destination, &mut files, &mut bytes)?;
            if storage::tree_digest(&entry.path()).map_err(|error| error.to_string())?
                != storage::tree_digest(&destination).map_err(|error| error.to_string())?
            {
                return Err(format!("Backup {text} changed while it was copied"));
            }
            copied.backups += 1;
        }
    }

    // Execution policies and host overrides, only when the target has none.
    let source_host = source_config.join(crate::paths::HOST_CONFIG);
    let target_host = target_config.join(crate::paths::HOST_CONFIG);
    if source_host.is_file() && !target_host.exists() {
        fs::create_dir_all(target_config).map_err(|error| error.to_string())?;
        copy_file_if_absent(&source_host, &target_host, &mut report.skipped_existing)?;
        report.host_config = true;
    }

    report.backups = copied.backups;
    report.traces = copied.traces;
    report.logs = copied.logs;
    report.reports = copied.reports;

    storage::private_dir(&target.join("imports")).map_err(|error| error.to_string())?;
    storage::write_json(
        &marker_path,
        &Marker {
            source: report.source.clone(),
            digest,
            at: storage::now(),
        },
    )
    .map_err(|error| error.to_string())?;
    Ok(report)
}

/// Digest of the state that matters for idempotency: preferences, history,
/// registry and host configuration.
fn source_digest(source: &Path) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    for name in [
        "preferences.json",
        "sessions.json",
        "registry.json",
        "recordings.json",
    ] {
        hash.update(name.as_bytes());
        match storage::regular_file(&source.join(name)) {
            Ok(file) => {
                let mut bytes = vec![];
                file.take(4 * 1024 * 1024 + 1)
                    .read_to_end(&mut bytes)
                    .map_err(|error| error.to_string())?;
                if bytes.len() > 4 * 1024 * 1024 {
                    return Err(format!("{name} is too large to import"));
                }
                hash.update((bytes.len() as u64).to_le_bytes());
                hash.update(bytes);
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => hash.update([0]),
            Err(error) => return Err(error.to_string()),
        }
    }
    Ok(format!("{:x}", hash.finalize()))
}

fn copy_file_if_absent(
    source: &Path,
    target: &Path,
    skipped: &mut Vec<String>,
) -> Result<bool, String> {
    if fs::symlink_metadata(source).is_err() {
        return Ok(false);
    }
    if fs::symlink_metadata(target).is_ok() {
        skipped.push(
            target
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| target.display().to_string()),
        );
        return Ok(false);
    }
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let mut input = storage::regular_file(source).map_err(|error| error.to_string())?;
    let size = input.metadata().map_err(|error| error.to_string())?.len();
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(target)
        .map_err(|error| error.to_string())?;
    let written = io::copy(&mut (&mut input).take(size + 1), &mut output)
        .map_err(|error| error.to_string())?;
    if written != size {
        return Err(format!("{} changed while it was copied", source.display()));
    }
    output.sync_all().map_err(|error| error.to_string())?;
    let source_hash = crate::adapters::hash_file(source).map_err(|error| error.to_string())?;
    let target_hash = crate::adapters::hash_file(target).map_err(|error| error.to_string())?;
    if source_hash != target_hash {
        return Err(format!("{} differs after copying", source.display()));
    }
    Ok(true)
}

/// Copies a tree of regular files and directories, rejecting links and bounding size.
fn copy_tree(source: &Path, target: &Path, files: &mut u64, bytes: &mut u64) -> Result<(), String> {
    for entry in fs::read_dir(source).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let kind = entry.file_type().map_err(|error| error.to_string())?;
        let destination = target.join(entry.file_name());
        if kind.is_dir() {
            storage::private_dir(&destination).map_err(|error| error.to_string())?;
            copy_tree(&entry.path(), &destination, files, bytes)?;
        } else if kind.is_file() {
            let mut input =
                storage::regular_file(&entry.path()).map_err(|error| error.to_string())?;
            let size = input.metadata().map_err(|error| error.to_string())?.len();
            *files += 1;
            *bytes = bytes.checked_add(size).ok_or("Import size overflow")?;
            if *files > MAX_FILES || *bytes > MAX_BYTES {
                return Err("The legacy backup exceeds the import limits".into());
            }
            let mut output = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&destination)
                .map_err(|error| error.to_string())?;
            if io::copy(&mut (&mut input).take(size + 1), &mut output)
                .map_err(|error| error.to_string())?
                != size
            {
                return Err("A backup file changed while it was copied".into());
            }
            output.sync_all().map_err(|error| error.to_string())?;
        } else {
            return Err("Legacy backups may only contain regular files and directories".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(root: &Path) -> (PathBuf, PathBuf, PathBuf, PathBuf) {
        let source = root.join("old/data");
        let target = root.join("new/data");
        let source_config = root.join("old/config");
        let target_config = root.join("new/config");
        fs::create_dir_all(&source).unwrap();
        fs::create_dir_all(&source_config).unwrap();
        fs::write(
            source.join("preferences.json"),
            br#"{"version":1,"selected":"cnf-v117-amd"}"#,
        )
        .unwrap();
        fs::write(source.join("sessions.json"), b"[]").unwrap();
        fs::write(
            source.join("registry.json"),
            br#"{"version":1,"active":{},"accepted":{}}"#,
        )
        .unwrap();
        fs::write(source.join("trace-abc.json"), b"{\"samples\":[]}").unwrap();
        fs::write(source.join("log-abc.txt"), b"log line\n").unwrap();
        let backup = source.join("backups/1-abc");
        fs::create_dir_all(backup.join("data/slot")).unwrap();
        fs::write(backup.join("metadata.json"), b"{}").unwrap();
        fs::write(backup.join("data/slot/save"), b"save bytes").unwrap();
        fs::create_dir_all(source.join("reports")).unwrap();
        fs::write(source.join("reports/session-1.json"), b"{}").unwrap();
        fs::write(
            source_config.join("host.json"),
            br#"{"execution":"standard"}"#,
        )
        .unwrap();
        (source, target, source_config, target_config)
    }

    #[test]
    fn import_is_verified_idempotent_and_leaves_the_source_untouched() {
        let root = tempfile::tempdir().unwrap();
        let (source, target, source_config, target_config) = fixture(root.path());
        let before = storage::tree_digest(&source).unwrap();
        let report = import(
            &source,
            &target,
            &source_config,
            &target_config,
            &[root.path().join("Games")],
        )
        .unwrap();
        assert!(!report.already_imported);
        assert!(report.preferences && report.sessions && report.registry && report.host_config);
        assert_eq!(
            (report.backups, report.traces, report.logs, report.reports),
            (1, 1, 1, 1)
        );
        assert_eq!(storage::tree_digest(&source).unwrap(), before);
        assert_eq!(
            fs::read(target.join("backups/1-abc/data/slot/save")).unwrap(),
            b"save bytes"
        );
        assert!(target_config.join("host.json").is_file());

        let target_before = storage::tree_digest(&target).unwrap();
        let second = import(&source, &target, &source_config, &target_config, &[]).unwrap();
        assert!(second.already_imported);
        assert_eq!(storage::tree_digest(&target).unwrap(), target_before);
        assert_eq!(storage::tree_digest(&source).unwrap(), before);
    }

    #[test]
    fn existing_target_files_are_never_overwritten() {
        let root = tempfile::tempdir().unwrap();
        let (source, target, source_config, target_config) = fixture(root.path());
        fs::create_dir_all(&target).unwrap();
        fs::write(target.join("preferences.json"), b"mine").unwrap();
        let report = import(&source, &target, &source_config, &target_config, &[]).unwrap();
        assert!(
            report
                .skipped_existing
                .contains(&"preferences.json".to_owned())
        );
        assert_eq!(fs::read(target.join("preferences.json")).unwrap(), b"mine");
        assert!(target.join("sessions.json").is_file());
    }

    #[test]
    fn backup_import_rejects_links() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("source");
        fs::create_dir_all(&source).unwrap();
        std::os::unix::fs::symlink("/etc/passwd", source.join("link")).unwrap();
        let target = root.path().join("target");
        fs::create_dir_all(&target).unwrap();
        let (mut files, mut bytes) = (0, 0);
        assert!(copy_tree(&source, &target, &mut files, &mut bytes).is_err());
        assert!(!target.join("link").exists());
    }

    #[test]
    fn importing_a_directory_into_itself_is_a_no_op() {
        let root = tempfile::tempdir().unwrap();
        let (source, _, source_config, target_config) = fixture(root.path());
        let before = storage::tree_digest(&source).unwrap();
        let report = import(&source, &source, &source_config, &target_config, &[]).unwrap();
        assert!(report.already_imported);
        assert_eq!(storage::tree_digest(&source).unwrap(), before);
    }
}

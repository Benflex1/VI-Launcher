//! Content-addressed local mod library (M02).
//!
//! Layout below the launcher data directory:
//!
//! ```text
//! mods/library/<content-digest>/          0500, immutable once committed
//!   content/…                             0500 dirs, 0400 files: an isolated copy
//!   record.json                           0400: ModRecord
//! mods/staging/op-<pid>-…/               shared StagingArea: import in progress,
//!                                         swept at startup when its owner is gone
//! mods/.trash-<digest>-<time>/            removal in progress, swept at startup
//! ```
//!
//! - A version is identified by its content digest
//!   ([`super::domain::content_digest`]), so two imports of identical bytes are
//!   the same version and an update is a new digest for the same mod ID.
//! - Content is always an isolated copy (copy-on-write clone where the
//!   filesystem supports it, otherwise a byte copy). It is never a hard link,
//!   so neither the user's source folder nor a later deployment can change
//!   library bytes through a shared inode.
//! - An import is bound to the preview the user saw: the expected digest must
//!   match the source at import time and the copy must match it again.
//! - Archives are unpacked only by the shared extractor
//!   ([`crate::archive::extract`] with [`crate::archive::Policy::MOD`]) into
//!   a private shared staging folder ([`crate::staging::StagingArea`]), then
//!   scanned and imported exactly like a folder.
//! - Commit is a single [`crate::staging::StagingDir::commit`] (no-replace
//!   rename) of a fully built staging folder; it is not a transaction engine.
//!   Deployment generations use the shared [`crate::transaction`] journal.
//!
//! Nothing here executes, loads or links mod content.

use super::domain::{
    self, FileClass, ModManifest, PackageProblem, PackageScan, ScannedFile, scan_package,
    scan_package_until,
};
use crate::archive::{self, Format, Policy};
use crate::cancel::CancelToken;
use crate::staging::{self, StagingArea, StagingDir};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::os::unix::io::AsRawFd;
use std::path::{Path, PathBuf};

pub const RECORD_SCHEMA: u32 = 1;
const RECORD_FILE: &str = "record.json";
const CONTENT_DIR: &str = "content";
/// Archive content inside its staging folder.
const UNPACKED: &str = "package";
const MAX_RECORD_BYTES: u64 = 4 * 1024 * 1024;

/// Where a library version came from. Only the selected item's own name is
/// kept, never its absolute path, so records are safe to show and export.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Source {
    pub kind: SourceKind,
    pub name: String,
    /// For a mod from the signed list: the SHA-256 the list gives for the
    /// downloaded file. Mods from disk have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SourceKind {
    Folder,
    Archive,
}

/// One immutable library version of a mod.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModRecord {
    pub schema: u32,
    /// Stable mod identity: the manifest `id`, else chosen at import.
    pub id: String,
    /// Version identity: the content digest of `files`.
    pub digest: String,
    pub name: String,
    /// The manifest's declared version label, if any. Display only.
    pub version: Option<String>,
    pub source: Source,
    pub imported_at: u64,
    pub total_bytes: u64,
    pub files: Vec<ScannedFile>,
    pub manifest: Option<ModManifest>,
    /// The files, and folders with a `/` at the end, that the signed list calls
    /// settings. The mod may only write them later.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub settings: Vec<String>,
}

impl ModRecord {
    /// Native code and scripts that VISE will run.
    pub fn code_files(&self) -> impl Iterator<Item = &ScannedFile> {
        let scripts = super::package::vise_package(
            self.source.asset.is_some(),
            self.manifest.as_ref(),
            &self.files,
        );
        self.files.iter().filter(move |file| {
            file.class.executes_code() || scripts && file.class != FileClass::Manifest
        })
    }

    fn problems(&self) -> Vec<String> {
        let mut problems = vec![];
        if self.schema != RECORD_SCHEMA {
            problems.push(format!("unsupported record schema {}", self.schema));
        }
        if !domain::valid_id(&self.id) {
            problems.push("invalid mod id".into());
        }
        if !domain::valid_digest(&self.digest) || domain::content_digest(&self.files) != self.digest
        {
            problems.push("record digest does not match its file list".into());
        }
        if let Some(manifest) = &self.manifest {
            if manifest.id != self.id {
                problems.push("record id differs from its manifest".into());
            }
            problems.extend(manifest.problems());
        }
        if self.files.iter().any(|file| file.class.rejected()) {
            problems.push("record lists a rejected file".into());
        }
        problems
    }
}

/// What the user sees before importing. Nothing has been copied yet.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportPreview {
    pub source: Source,
    /// Package root relative to the selected folder (`""` or one wrapper folder).
    pub package_root: String,
    /// The mod ID the import will use: the manifest's, else derived from the name.
    pub proposed_id: Option<String>,
    /// Whether the user may choose the ID (only without a manifest).
    pub id_editable: bool,
    pub scan: PackageScan,
    /// The same content is already in the library under this mod ID.
    pub existing: Option<String>,
    /// Other library versions of the same mod ID (an update).
    pub other_versions: Vec<String>,
}

impl ImportPreview {
    pub fn importable(&self) -> bool {
        self.scan.importable() && self.proposed_id.is_some()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "outcome")]
pub enum ImportOutcome {
    Added { record: Box<ModRecord> },
    AlreadyPresent { record: Box<ModRecord> },
}

impl ImportOutcome {
    #[cfg(test)]
    pub fn record(&self) -> &ModRecord {
        match self {
            Self::Added { record } | Self::AlreadyPresent { record } => record,
        }
    }
}

pub struct Library {
    root: PathBuf,
}

impl Library {
    pub fn new(data: &Path) -> Self {
        Self {
            root: data.join("mods"),
        }
    }

    fn objects(&self) -> PathBuf {
        self.root.join("library")
    }

    fn staging(&self) -> PathBuf {
        self.root.join("staging")
    }

    fn object(&self, digest: &str) -> Result<PathBuf, String> {
        if !domain::valid_digest(digest) {
            return Err("Invalid mod version digest".into());
        }
        Ok(self.objects().join(digest))
    }

    /// Read-only content folder of one version, for verification and (M05)
    /// deployment by copy.
    pub fn content_dir(&self, digest: &str) -> Result<PathBuf, String> {
        Ok(self.object(digest)?.join(CONTENT_DIR))
    }

    fn area(&self) -> Result<StagingArea, String> {
        crate::storage::private_dir(&self.root).map_err(|error| error.to_string())?;
        crate::storage::private_dir(&self.objects()).map_err(|error| error.to_string())?;
        StagingArea::new(&self.staging()).map_err(|error| error.to_string())
    }

    /// A private folder to download and unpack in, removed when dropped. It
    /// has room for `bytes`.
    pub fn stage(&self, bytes: u64) -> Result<StagingDir, String> {
        let area = self.area()?;
        staging::ensure_free_space(area.root(), bytes)?;
        area.create("mod-download")
            .map_err(|error| error.to_string())
    }

    /// Scans a selected folder without copying anything.
    pub fn preview_folder(&self, selected: &Path) -> Result<ImportPreview, String> {
        let source = Source {
            kind: SourceKind::Folder,
            name: display_name(selected)?,
            asset: None,
        };
        self.preview_tree(selected, source)
    }

    /// Unpacks an archive into a private staging folder with the shared
    /// extractor and scans it. Nothing reaches the library; the staging
    /// folder is removed when this returns.
    pub fn preview_archive(
        &self,
        archive: &Path,
        cancel: &CancelToken,
    ) -> Result<ImportPreview, String> {
        self.unpack(archive, cancel)
            .map(|(_stage, preview)| preview)
    }

    /// Imports the previewed archive. It is unpacked again and must produce
    /// exactly the previewed digest; `chosen_id` as for
    /// [`Self::import_folder`].
    pub fn import_archive(
        &self,
        archive: &Path,
        expected_digest: &str,
        chosen_id: Option<&str>,
        now: u64,
        cancel: &CancelToken,
    ) -> Result<ImportOutcome, String> {
        let (stage, preview) = self.unpack(archive, cancel)?;
        let unpacked = stage.path().join(UNPACKED);
        let outcome = self.import_tree(&unpacked, preview, expected_digest, chosen_id, vec![], now);
        drop(stage);
        outcome
    }

    fn unpack(
        &self,
        archive: &Path,
        cancel: &CancelToken,
    ) -> Result<(StagingDir, ImportPreview), String> {
        let name = display_name(archive)?;
        let format = Format::from_name(&name).ok_or("Choose a .zip, .tar.gz or .tgz archive")?;
        let metadata = fs::symlink_metadata(archive).map_err(|error| error.to_string())?;
        if !metadata.is_file() {
            return Err("Choose an archive file, not a folder or a link".into());
        }
        let area = self.area()?;
        // The archive's size is a lower bound for its unpacked content; the
        // extractor's limits bound the rest and report a full disk cleanly.
        staging::ensure_free_space(area.root(), metadata.len())?;
        let stage = area
            .create("mod-archive")
            .map_err(|error| error.to_string())?;
        let unpacked = stage.path().join(UNPACKED);
        fs::create_dir(&unpacked).map_err(|error| error.to_string())?;
        archive::extract(archive, format, &unpacked, Policy::MOD, cancel)?;
        cancel.check()?;
        let preview = self.preview_tree(
            &unpacked,
            Source {
                kind: SourceKind::Archive,
                name,
                asset: None,
            },
        )?;
        Ok((stage, preview))
    }

    fn preview_tree(&self, selected: &Path, source: Source) -> Result<ImportPreview, String> {
        let root = domain::package_root(selected).map_err(|error| error.to_string())?;
        let scan = scan_package(&root).map_err(|error| error.to_string())?;
        let name = source.name.clone();
        let package_root = root
            .strip_prefix(selected)
            .ok()
            .and_then(Path::to_str)
            .unwrap_or_default()
            .to_owned();
        let (proposed_id, id_editable) = match &scan.manifest {
            Some(manifest) => (Some(manifest.id.clone()), false),
            None => (domain::derive_mod_id(&name), true),
        };
        let records = self.records();
        let existing = records
            .iter()
            .find(|record| record.digest == scan.digest)
            .map(|record| record.id.clone());
        let other_versions = records
            .iter()
            .filter(|record| {
                Some(&record.id) == proposed_id.as_ref() && record.digest != scan.digest
            })
            .map(|record| record.digest.clone())
            .collect();
        Ok(ImportPreview {
            source,
            package_root,
            proposed_id,
            id_editable,
            scan,
            existing,
            other_versions,
        })
    }

    /// Imports the previewed folder. `expected_digest` is the preview's digest;
    /// any change since the preview aborts with nothing written. `chosen_id`
    /// is honoured only for packages without a manifest.
    pub fn import_folder(
        &self,
        selected: &Path,
        expected_digest: &str,
        chosen_id: Option<&str>,
        now: u64,
    ) -> Result<ImportOutcome, String> {
        let preview = self.preview_folder(selected)?;
        self.import_tree(selected, preview, expected_digest, chosen_id, vec![], now)
    }

    /// Imports a package the launcher made from a file of the signed list
    /// (`super::package`), whose SHA-256 is `asset`.
    pub fn import_listed(
        &self,
        package: &Path,
        name: String,
        asset: &str,
        settings: Vec<String>,
        now: u64,
    ) -> Result<ModRecord, String> {
        let source = Source {
            kind: SourceKind::Archive,
            name,
            asset: Some(asset.to_owned()),
        };
        let mut preview = self.preview_tree(package, source)?;
        // Scripts are loaded by the mod they need, not by the runtime.
        let scripts = |manifest: &ModManifest| !manifest.requires.is_empty();
        if preview.scan.manifest.as_ref().is_some_and(scripts) {
            let none = |problem: &PackageProblem| matches!(problem, PackageProblem::NoPlugins);
            preview.scan.problems.retain(|problem| !none(problem));
        }
        // The list says which plugins belong in a folder of their own, where
        // the mod or its loader looks for them. They still have to be some.
        for problem in std::mem::take(&mut preview.scan.problems) {
            let PackageProblem::NestedPlugin { path } = &problem else {
                preview.scan.problems.push(problem);
                continue;
            };
            let file = preview.scan.files.iter().find(|file| file.path == *path);
            if let Some(detail) = file.and_then(ScannedFile::unloadable) {
                preview.scan.problems.push(PackageProblem::NotX64Plugin {
                    path: path.clone(),
                    detail: detail.into(),
                });
            }
        }
        if !preview.scan.importable() {
            return Err(describe_problems(&preview.scan.problems));
        }
        let digest = preview.scan.digest.clone();
        let outcome = self.import_tree(package, preview, &digest, None, settings, now)?;
        Ok(match outcome {
            ImportOutcome::Added { record } | ImportOutcome::AlreadyPresent { record } => *record,
        })
    }

    fn import_tree(
        &self,
        selected: &Path,
        preview: ImportPreview,
        expected_digest: &str,
        chosen_id: Option<&str>,
        settings: Vec<String>,
        now: u64,
    ) -> Result<ImportOutcome, String> {
        if preview.scan.digest != expected_digest {
            return Err(format!(
                "The {} changed after the preview. Review it again before importing.",
                match preview.source.kind {
                    SourceKind::Folder => "folder",
                    SourceKind::Archive => "archive",
                }
            ));
        }
        if !preview.scan.importable() {
            return Err(format!(
                "This folder cannot be imported: {}",
                describe_problems(&preview.scan.problems)
            ));
        }
        let id = match (&preview.scan.manifest, chosen_id) {
            (Some(manifest), Some(chosen)) if chosen != manifest.id => {
                return Err("This mod declares its own id in vi-mod.json".into());
            }
            (Some(manifest), _) => manifest.id.clone(),
            (None, Some(chosen)) if domain::valid_id(chosen) => chosen.to_owned(),
            (None, Some(_)) => {
                return Err("A mod id may only contain letters, digits, '-' and '_'".into());
            }
            (None, None) => preview
                .proposed_id
                .clone()
                .ok_or("Choose an id for this mod")?,
        };
        let digest = preview.scan.digest.clone();
        if let Ok(record) = self.record(&digest) {
            if record.id != id {
                return Err(format!(
                    "The same content is already in the library as '{}'",
                    record.id
                ));
            }
            return Ok(ImportOutcome::AlreadyPresent {
                record: Box::new(record),
            });
        }
        let root = selected.join(&preview.package_root);
        let manifest = preview.scan.manifest.clone();
        let record = ModRecord {
            schema: RECORD_SCHEMA,
            name: manifest
                .as_ref()
                .map_or_else(|| id.clone(), |manifest| manifest.name.clone()),
            version: manifest
                .as_ref()
                .and_then(|manifest| manifest.version.clone()),
            id,
            digest: digest.clone(),
            source: preview.source,
            imported_at: now,
            total_bytes: preview.scan.total_bytes,
            files: preview.scan.files,
            manifest,
            settings,
        };
        self.commit(&root, record)
            .map(|record| ImportOutcome::Added {
                record: Box::new(record),
            })
    }

    fn commit(&self, source_root: &Path, record: ModRecord) -> Result<ModRecord, String> {
        let io = |error: io::Error| error.to_string();
        let area = self.area()?;
        staging::ensure_free_space(area.root(), record.total_bytes)?;
        let stage = area.create("mod-import").map_err(io)?;
        let content = stage.path().join(CONTENT_DIR);
        fs::create_dir(&content).map_err(io)?;
        for file in &record.files {
            let target = content.join(&file.path);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(io)?;
            }
            let sha = isolated_copy(
                &source_root.join(&file.path),
                &target,
                file.size,
                &CancelToken::new(),
            )
            .map_err(|error| format!("Cannot copy {}: {error}", file.path))?;
            if sha != file.sha256 {
                return Err(format!(
                    "{} changed during the import. Nothing was added.",
                    file.path
                ));
            }
        }
        // The isolated copy must be exactly what the preview showed.
        let copied = scan_package(&content).map_err(|error| error.to_string())?;
        if copied.digest != record.digest {
            return Err("The imported copy differs from the preview. Nothing was added.".into());
        }
        let bytes = serde_json::to_vec_pretty(&record).map_err(|error| error.to_string())?;
        write_new(&stage.path().join(RECORD_FILE), &bytes).map_err(io)?;
        seal(&content).map_err(io)?;
        let target = self.object(&record.digest)?;
        // On failure the staging folder is dropped (and removed) here.
        if let Err(error) = stage.commit(None, &target) {
            return match self.record(&record.digest) {
                Ok(existing) if existing.id == record.id => Ok(existing),
                _ => Err(format!("Cannot add the mod to the library: {error}")),
            };
        }
        fs::set_permissions(&target, fs::Permissions::from_mode(0o500)).map_err(io)?;
        Ok(record)
    }

    /// Reads one version's record and checks it is internally consistent.
    pub fn record(&self, digest: &str) -> Result<ModRecord, String> {
        let path = self.object(digest)?.join(RECORD_FILE);
        let mut bytes = vec![];
        crate::storage::regular_file(&path)
            .and_then(|file| file.take(MAX_RECORD_BYTES + 1).read_to_end(&mut bytes))
            .map_err(|error| format!("Cannot read mod record {digest}: {error}"))?;
        if bytes.len() as u64 > MAX_RECORD_BYTES {
            return Err(format!("Mod record {digest} is too large"));
        }
        let record: ModRecord = serde_json::from_slice(&bytes)
            .map_err(|error| format!("Mod record {digest} is invalid: {error}"))?;
        let problems = record.problems();
        if !problems.is_empty() || record.digest != digest {
            return Err(format!(
                "Mod record {digest} is inconsistent: {}",
                problems.join("; ")
            ));
        }
        Ok(record)
    }

    /// Every readable, consistent version, sorted by mod ID then import time.
    /// Unreadable entries are skipped here and reported by [`Self::verify`].
    pub fn records(&self) -> Vec<ModRecord> {
        let Ok(entries) = fs::read_dir(self.objects()) else {
            return vec![];
        };
        let mut records: Vec<ModRecord> = entries
            .flatten()
            .filter_map(|entry| entry.file_name().to_str().map(str::to_owned))
            .filter(|name| domain::valid_digest(name))
            .filter_map(|digest| self.record(&digest).ok())
            .collect();
        records.sort_by(|a, b| {
            a.id.cmp(&b.id)
                .then(a.imported_at.cmp(&b.imported_at))
                .then(a.digest.cmp(&b.digest))
        });
        records
    }

    /// Re-hashes a version's content against its record. Detects edited,
    /// added, removed or linked files.
    pub fn verify(&self, digest: &str) -> Result<(), String> {
        self.verify_until(digest, &CancelToken::new())
    }

    pub fn verify_until(&self, digest: &str, cancel: &CancelToken) -> Result<(), String> {
        let record = self.record(digest)?;
        let scan = scan_package_until(&self.content_dir(digest)?, cancel)
            .map_err(|error| format!("Mod content {digest} cannot be read: {error}"))?;
        if scan.digest != record.digest || scan.files != record.files {
            return Err(format!(
                "The library copy of '{}' was modified. Remove it and import it again.",
                record.id
            ));
        }
        Ok(())
    }

    /// Removes one version. Refused while a profile refers to it: `referenced`
    /// is `ModProfiles::referenced_digests`. The folder is renamed aside first,
    /// so a crash never leaves a half-deleted version that still looks valid.
    pub fn remove(&self, digest: &str, referenced: &BTreeSet<String>) -> Result<(), String> {
        let object = self.object(digest)?;
        if referenced.contains(digest) {
            return Err(
                "A mod profile still uses this version. Remove it from every profile first.".into(),
            );
        }
        if !fs::symlink_metadata(&object).is_ok_and(|meta| meta.is_dir()) {
            return Err("That mod version is not in the library".into());
        }
        let trash = self
            .root
            .join(format!(".trash-{digest}-{}", crate::storage::now()));
        staging::move_noreplace(&object, &trash).map_err(|error| error.to_string())?;
        staging::remove_tree(&trash).map_err(|error| error.to_string())
    }

    /// Removes interrupted imports and removals. Called at startup, before any
    /// mod operation, under the operation lease.
    pub fn sweep(&self) {
        if self.staging().is_dir()
            && let Ok(area) = StagingArea::new(&self.staging())
        {
            area.sweep();
        }
        if let Ok(entries) = fs::read_dir(&self.root) {
            for entry in entries.flatten() {
                if entry
                    .file_name()
                    .to_str()
                    .is_some_and(|name| name.starts_with(".trash-"))
                {
                    let _ = staging::remove_tree(&entry.path());
                }
            }
        }
    }
}

fn display_name(selected: &Path) -> Result<String, String> {
    let name = selected
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("Select a folder with a readable name")?;
    Ok(name.chars().take(200).collect())
}

fn describe_problems(problems: &[PackageProblem]) -> String {
    let first = problems.first().map(|problem| match problem {
        PackageProblem::RejectedFile { path, class } => match class {
            FileClass::Installer => format!("{path} is an installer or script and is never run"),
            FileClass::ProtectedName => format!("{path} would replace a protected runtime module"),
            FileClass::ShaderReplacement => format!("{path} would replace reviewed shaders"),
            FileClass::GameArchive => format!("{path} is a game archive"),
            _ => format!("{path} cannot be imported"),
        },
        PackageProblem::NotX64Plugin { path, detail } => format!("{path}: {detail}"),
        PackageProblem::NestedPlugin { path } => {
            format!("{path} is a plugin below the top level and would not load")
        }
        PackageProblem::HiddenExecutable { path } => {
            format!("{path} starts like a program but has a data name, so it is not imported")
        }
        PackageProblem::CaseCollision { paths } => {
            format!("{} differ only in letter case", paths.join(" and "))
        }
        PackageProblem::InvalidManifest { problems } => {
            format!("vi-mod.json: {}", problems.join("; "))
        }
        PackageProblem::NoPlugins => "The folder contains no .dll or .asi plugin".into(),
    });
    format!(
        "{}{}",
        first.unwrap_or_default(),
        if problems.len() > 1 {
            format!(" (and {} more problems)", problems.len() - 1)
        } else {
            String::new()
        }
    )
}

/// Copies one regular file into a new file and returns the SHA-256 of the
/// bytes written. Tries a copy-on-write clone first (`FICLONE`), which shares
/// extents but never an inode, then falls back to a byte copy. Never follows
/// links and never replaces an existing file.
pub(super) fn isolated_copy(
    source: &Path,
    target: &Path,
    expected_size: u64,
    cancel: &CancelToken,
) -> io::Result<String> {
    let mut input = crate::storage::regular_file(source)?;
    if input.metadata()?.len() != expected_size {
        return Err(io::Error::other("the file size changed"));
    }
    let mut output = OpenOptions::new()
        .write(true)
        .read(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(target)?;
    let cloned = unsafe { libc::ioctl(output.as_raw_fd(), libc::FICLONE, input.as_raw_fd()) } == 0;
    let mut sha = Sha256::new();
    if cloned {
        let reader = File::open(target)?;
        io::copy(&mut cancel.watch(reader.take(expected_size + 1)), &mut sha)?;
    } else {
        let mut buffer = vec![0u8; 256 * 1024];
        let mut total = 0u64;
        loop {
            cancel.check().map_err(io::Error::other)?;
            let read = input.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            total += read as u64;
            if total > expected_size {
                return Err(io::Error::other("the file grew while it was copied"));
            }
            sha.update(&buffer[..read]);
            output.write_all(&buffer[..read])?;
        }
    }
    if output.metadata()?.len() != expected_size {
        return Err(io::Error::other("the copy has an unexpected size"));
    }
    output.sync_all()?;
    Ok(format!("{:x}", sha.finalize()))
}

fn write_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o400)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// Makes a content tree read-only: files 0400, folders 0500 (deepest first).
pub(super) fn seal(root: &Path) -> io::Result<()> {
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_dir() {
            seal(&entry.path())?;
        } else if kind.is_file() {
            fs::set_permissions(entry.path(), fs::Permissions::from_mode(0o400))?;
        } else {
            return Err(io::Error::other("unexpected entry in a mod copy"));
        }
    }
    fs::set_permissions(root, fs::Permissions::from_mode(0o500))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mods::domain::tests::{fake_pe, x64_dll};
    use std::os::unix::fs::MetadataExt;

    fn write(root: &Path, relative: &str, bytes: &[u8]) {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    fn package(name: &str) -> (tempfile::TempDir, PathBuf) {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join(name);
        write(&folder, "overlay.asi", &x64_dll());
        write(&folder, "overlay/config.ini", b"enabled=1\n");
        (temp, folder)
    }

    fn import(library: &Library, folder: &Path) -> ModRecord {
        let preview = library.preview_folder(folder).unwrap();
        assert!(preview.importable(), "{:?}", preview.scan.problems);
        library
            .import_folder(folder, &preview.scan.digest, None, 7)
            .unwrap()
            .record()
            .clone()
    }

    #[test]
    fn import_makes_an_isolated_read_only_copy_bound_to_the_preview() {
        let data = tempfile::tempdir().unwrap();
        let library = Library::new(data.path());
        let (_temp, folder) = package("Example Overlay");
        let preview = library.preview_folder(&folder).unwrap();
        assert_eq!(preview.proposed_id.as_deref(), Some("example-overlay"));
        assert!(preview.id_editable && preview.existing.is_none());
        assert_eq!(preview.source.name, "Example Overlay");

        let record = import(&library, &folder);
        assert_eq!(record.id, "example-overlay");
        assert_eq!(record.digest, preview.scan.digest);
        assert_eq!(record.imported_at, 7);
        library.verify(&record.digest).unwrap();

        let content = library.content_dir(&record.digest).unwrap();
        let copy = content.join("overlay.asi");
        // An isolated copy: never the source inode, never writable.
        assert_ne!(
            fs::metadata(&copy).unwrap().ino(),
            fs::metadata(folder.join("overlay.asi")).unwrap().ino()
        );
        assert_eq!(fs::metadata(&copy).unwrap().mode() & 0o777, 0o400);
        assert_eq!(fs::metadata(&content).unwrap().mode() & 0o777, 0o500);
        assert!(fs::OpenOptions::new().write(true).open(&copy).is_err());

        // Changing the user's folder afterwards does not touch the library.
        fs::write(folder.join("overlay/config.ini"), b"enabled=0\n").unwrap();
        library.verify(&record.digest).unwrap();
        assert_eq!(library.records(), vec![record]);
    }

    #[test]
    fn a_folder_changed_after_the_preview_is_not_imported() {
        let data = tempfile::tempdir().unwrap();
        let library = Library::new(data.path());
        let (_temp, folder) = package("overlay");
        let preview = library.preview_folder(&folder).unwrap();
        write(&folder, "extra.ini", b"added later");
        let error = library
            .import_folder(&folder, &preview.scan.digest, None, 1)
            .unwrap_err();
        assert!(error.contains("changed after the preview"), "{error}");
        assert!(library.records().is_empty());
    }

    #[test]
    fn identical_content_is_one_version_and_updates_are_new_digests() {
        let data = tempfile::tempdir().unwrap();
        let library = Library::new(data.path());
        let (_temp, folder) = package("overlay");
        let first = import(&library, &folder);
        let preview = library.preview_folder(&folder).unwrap();
        assert_eq!(preview.existing.as_deref(), Some("overlay"));
        assert!(matches!(
            library
                .import_folder(&folder, &preview.scan.digest, None, 2)
                .unwrap(),
            ImportOutcome::AlreadyPresent { .. }
        ));
        assert!(
            library
                .import_folder(&folder, &preview.scan.digest, Some("other-name"), 2)
                .unwrap_err()
                .contains("already in the library")
        );

        write(&folder, "overlay/config.ini", b"enabled=2\n");
        let update = library.preview_folder(&folder).unwrap();
        assert_eq!(update.other_versions, vec![first.digest.clone()]);
        let second = import(&library, &folder);
        assert_ne!(second.digest, first.digest);
        assert_eq!(library.records().len(), 2);
    }

    #[test]
    fn manifest_ids_win_and_wrapper_folders_are_unwrapped() {
        let data = tempfile::tempdir().unwrap();
        let library = Library::new(data.path());
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("download");
        write(&folder, "pack-1.0/overlay.asi", &x64_dll());
        write(
            &folder,
            "pack-1.0/vi-mod.json",
            br#"{"schema":1,"id":"declared-id","name":"Declared","version":"1.0"}"#,
        );
        let preview = library.preview_folder(&folder).unwrap();
        assert_eq!(preview.package_root, "pack-1.0");
        assert_eq!(preview.proposed_id.as_deref(), Some("declared-id"));
        assert!(!preview.id_editable);
        assert!(
            library
                .import_folder(&folder, &preview.scan.digest, Some("mine"), 1)
                .unwrap_err()
                .contains("declares its own id")
        );
        let record = import(&library, &folder);
        assert_eq!(record.name, "Declared");
        assert_eq!(record.version.as_deref(), Some("1.0"));
        assert!(
            record
                .files
                .iter()
                .all(|file| !file.path.starts_with("pack-1.0"))
        );
    }

    #[test]
    fn unsafe_or_unloadable_packages_are_refused_with_a_reason() {
        let data = tempfile::tempdir().unwrap();
        let library = Library::new(data.path());
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("bad");
        write(
            &folder,
            "old.asi",
            &fake_pe(crate::mods::domain::MACHINE_I386, true, false),
        );
        let preview = library.preview_folder(&folder).unwrap();
        assert!(!preview.importable());
        let error = library
            .import_folder(&folder, &preview.scan.digest, None, 1)
            .unwrap_err();
        assert!(error.contains("32-bit"), "{error}");

        write(&folder, "setup.exe", b"MZ");
        let error = library
            .import_folder(
                &folder,
                &library.preview_folder(&folder).unwrap().scan.digest,
                None,
                1,
            )
            .unwrap_err();
        assert!(
            error.contains("problems") || error.contains("never run"),
            "{error}"
        );
        assert!(library.records().is_empty());
        assert!(!data.path().join("mods/library").exists() || library.records().is_empty());
    }

    #[test]
    fn tampering_is_detected_and_removal_respects_references() {
        let data = tempfile::tempdir().unwrap();
        let library = Library::new(data.path());
        let (_temp, folder) = package("overlay");
        let record = import(&library, &folder);
        let copy = library
            .content_dir(&record.digest)
            .unwrap()
            .join("overlay/config.ini");
        fs::set_permissions(copy.parent().unwrap(), fs::Permissions::from_mode(0o700)).unwrap();
        fs::set_permissions(&copy, fs::Permissions::from_mode(0o600)).unwrap();
        fs::write(&copy, b"tampered").unwrap();
        assert!(
            library
                .verify(&record.digest)
                .unwrap_err()
                .contains("modified")
        );

        let referenced = BTreeSet::from([record.digest.clone()]);
        assert!(library.remove(&record.digest, &referenced).is_err());
        library.remove(&record.digest, &BTreeSet::new()).unwrap();
        assert!(library.records().is_empty());
        assert!(library.remove(&record.digest, &BTreeSet::new()).is_err());
        assert!(library.remove("../escape", &BTreeSet::new()).is_err());
    }

    #[test]
    fn a_tampered_record_is_not_listed() {
        let data = tempfile::tempdir().unwrap();
        let library = Library::new(data.path());
        let (_temp, folder) = package("overlay");
        let record = import(&library, &folder);
        let object = data.path().join("mods/library").join(&record.digest);
        fs::set_permissions(&object, fs::Permissions::from_mode(0o700)).unwrap();
        let path = object.join(RECORD_FILE);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        let mut value: serde_json::Value =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        value["files"][0]["sha256"] = "0".repeat(64).into();
        fs::write(&path, serde_json::to_vec(&value).unwrap()).unwrap();
        assert!(library.records().is_empty());
        assert!(library.record(&record.digest).is_err());
    }

    fn staging_is_empty(data: &Path) -> bool {
        fs::read_dir(data.join("mods/staging")).map_or(true, |mut entries| entries.next().is_none())
    }

    fn archive_file(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
        let path = dir.join(name);
        fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn archives_are_unpacked_by_the_shared_extractor_and_bound_to_the_preview() {
        use crate::archive::tests::zip_bytes;
        let data = tempfile::tempdir().unwrap();
        let library = Library::new(data.path());
        let downloads = tempfile::tempdir().unwrap();
        let dll = x64_dll();
        let zip = archive_file(
            downloads.path(),
            "Example Overlay 1.0.zip",
            &zip_bytes(&[
                ("Example Overlay/", None),
                ("Example Overlay/overlay.asi", Some(&dll)),
                ("Example Overlay/overlay/config.ini", Some(b"enabled=1\n")),
            ]),
        );
        let cancel = CancelToken::new();
        let preview = library.preview_archive(&zip, &cancel).unwrap();
        assert!(preview.importable(), "{:?}", preview.scan.problems);
        assert_eq!(preview.source.kind, SourceKind::Archive);
        assert_eq!(preview.source.name, "Example Overlay 1.0.zip");
        assert_eq!(preview.package_root, "Example Overlay");
        assert_eq!(preview.proposed_id.as_deref(), Some("example-overlay-1-0"));
        // Previewing leaves nothing behind.
        assert!(staging_is_empty(data.path()) && library.records().is_empty());

        let record = library
            .import_archive(
                &zip,
                &preview.scan.digest,
                Some("example-overlay"),
                3,
                &cancel,
            )
            .unwrap()
            .record()
            .clone();
        assert_eq!(record.source.kind, SourceKind::Archive);
        library.verify(&record.digest).unwrap();
        assert!(staging_is_empty(data.path()));

        // The same bytes from a folder are the same library version.
        let (_temp, folder) = package("example-overlay");
        let folder_preview = library.preview_folder(&folder).unwrap();
        assert_eq!(folder_preview.scan.digest, record.digest);
        assert_eq!(folder_preview.existing.as_deref(), Some("example-overlay"));

        // An archive replaced after the preview is refused.
        fs::write(
            &zip,
            zip_bytes(&[("overlay.asi", Some(&dll)), ("extra.ini", Some(b"x"))]),
        )
        .unwrap();
        let error = library
            .import_archive(&zip, &preview.scan.digest, None, 4, &cancel)
            .unwrap_err();
        assert!(
            error.contains("archive changed after the preview"),
            "{error}"
        );
        assert_eq!(library.records().len(), 1);
        assert!(staging_is_empty(data.path()));
    }

    #[test]
    fn unsafe_colliding_unsupported_or_cancelled_archives_add_nothing() {
        use crate::archive::tests::{targz_bytes, zip_bytes};
        use tar::EntryType;
        let data = tempfile::tempdir().unwrap();
        let library = Library::new(data.path());
        let downloads = tempfile::tempdir().unwrap();
        let dll = x64_dll();
        let cancel = CancelToken::new();
        let cases = [
            archive_file(
                downloads.path(),
                "traversal.zip",
                &zip_bytes(&[("../escape.asi", Some(&dll))]),
            ),
            archive_file(
                downloads.path(),
                "case.zip",
                &zip_bytes(&[("Overlay.asi", Some(&dll)), ("overlay.ASI", Some(&dll))]),
            ),
            archive_file(
                downloads.path(),
                "link.tar.gz",
                &targz_bytes(&[
                    ("overlay.asi", EntryType::Regular, &dll),
                    ("passwd", EntryType::Symlink, b""),
                ]),
            ),
            archive_file(downloads.path(), "plugin.rar", b"Rar!"),
        ];
        for archive in &cases {
            assert!(
                library.preview_archive(archive, &cancel).is_err(),
                "{}",
                archive.display()
            );
            assert!(
                library
                    .import_archive(archive, &"0".repeat(64), None, 1, &cancel)
                    .is_err()
            );
        }
        // Folders that differ only in case are refused by the shared
        // extractor; the package scan blocks them too (defence in depth,
        // covered for folders in `mods::domain`).
        let folders = archive_file(
            downloads.path(),
            "nested-case.zip",
            &zip_bytes(&[
                ("overlay.asi", Some(&dll)),
                ("Data/a.ini", Some(b"a")),
                ("data/b.ini", Some(b"b")),
            ]),
        );
        let error = library.preview_archive(&folders, &cancel).unwrap_err();
        assert!(error.contains("same folder"), "{error}");
        assert!(
            library
                .import_archive(&folders, &"0".repeat(64), None, 1, &cancel)
                .is_err()
        );

        // A folder is not an archive, even with an archive name.
        let fake = downloads.path().join("folder.zip");
        fs::create_dir(&fake).unwrap();
        assert!(library.preview_archive(&fake, &cancel).is_err());

        let good = archive_file(
            downloads.path(),
            "good.tgz",
            &targz_bytes(&[("overlay.asi", EntryType::Regular, &dll)]),
        );
        let cancelled = CancelToken::new();
        cancelled.cancel();
        assert!(library.preview_archive(&good, &cancelled).is_err());
        assert!(library.records().is_empty());
        assert!(staging_is_empty(data.path()));
        assert!(
            library
                .preview_archive(&good, &cancel)
                .unwrap()
                .importable()
        );
    }

    #[test]
    fn interrupted_imports_and_removals_are_swept() {
        let data = tempfile::tempdir().unwrap();
        let library = Library::new(data.path());
        // A staging folder of a process that no longer exists.
        let stage = data
            .path()
            .join("mods/staging/op-999999999-0-0-mod-import/content");
        write(&stage, "a.asi", b"x");
        fs::set_permissions(&stage, fs::Permissions::from_mode(0o500)).unwrap();
        let trash = data.path().join("mods/.trash-abc-1");
        write(&trash, "f", b"x");
        fs::set_permissions(&trash, fs::Permissions::from_mode(0o500)).unwrap();
        let (_temp, folder) = package("overlay");
        let kept = import(&library, &folder);
        library.sweep();
        assert!(
            !data
                .path()
                .join("mods/staging/op-999999999-0-0-mod-import")
                .exists()
        );
        assert!(!trash.exists());
        library.verify(&kept.digest).unwrap();
    }
}

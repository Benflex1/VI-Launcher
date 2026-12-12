//! Content-addressed local mod library (M02).
//!
//! Layout below the launcher data directory:
//!
//! ```text
//! mods/library/<content-digest>/          0500, immutable once committed
//!   content/…                             0500 dirs, 0400 files: an isolated copy
//!   record.json                           0400: ModRecord
//! mods/staging/<random>/                  import in progress, swept at startup
//! mods/.trash-<digest>-<random>/          removal in progress, swept at startup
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
//! - Commit is a single no-replace rename of a fully built staging folder.
//!   This is the same pattern save backups use; it is not a transaction
//!   engine. Deployment generations (M05) will use the shared lifecycle
//!   transaction primitives instead.
//!
//! Nothing here executes, loads or links mod content.

use super::domain::{
    self, FileClass, ModManifest, PackageProblem, PackageScan, ScannedFile, scan_package,
};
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
const MAX_RECORD_BYTES: u64 = 4 * 1024 * 1024;

/// Where a library version came from. Only the selected item's own name is
/// kept, never its absolute path, so records are safe to show and export.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Source {
    pub kind: SourceKind,
    pub name: String,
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
}

impl ModRecord {
    /// Files that contain native code the runtime or another plugin may load.
    pub fn code_files(&self) -> impl Iterator<Item = &ScannedFile> {
        self.files.iter().filter(|file| file.class.executes_code())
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

    /// Scans a selected folder without copying anything.
    pub fn preview_folder(&self, selected: &Path) -> Result<ImportPreview, String> {
        let root = domain::package_root(selected).map_err(|error| error.to_string())?;
        let scan = scan_package(&root).map_err(|error| error.to_string())?;
        let name = display_name(selected)?;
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
            source: Source {
                kind: SourceKind::Folder,
                name,
            },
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
        if preview.scan.digest != expected_digest {
            return Err(
                "The folder changed after the preview. Review it again before importing.".into(),
            );
        }
        if !preview.scan.importable() {
            return Err(describe_problems(&preview.scan.problems));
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
        };
        self.commit(&root, record)
            .map(|record| ImportOutcome::Added {
                record: Box::new(record),
            })
    }

    fn commit(&self, source_root: &Path, record: ModRecord) -> Result<ModRecord, String> {
        let io = |error: io::Error| error.to_string();
        crate::storage::private_dir(&self.root).map_err(io)?;
        crate::storage::private_dir(&self.objects()).map_err(io)?;
        crate::storage::private_dir(&self.staging()).map_err(io)?;
        let stage = tempfile::Builder::new()
            .prefix("import-")
            .tempdir_in(self.staging())
            .map_err(io)?;
        let content = stage.path().join(CONTENT_DIR);
        fs::create_dir(&content).map_err(io)?;
        for file in &record.files {
            let target = content.join(&file.path);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(io)?;
            }
            let sha = isolated_copy(&source_root.join(&file.path), &target, file.size)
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
        let stage = stage.keep();
        if let Err(error) = rename_noreplace(&stage, &target) {
            let _ = force_remove(&stage);
            return match self.record(&record.digest) {
                Ok(existing) if existing.id == record.id => Ok(existing),
                _ => Err(format!("Cannot add the mod to the library: {error}")),
            };
        }
        fs::set_permissions(&target, fs::Permissions::from_mode(0o500)).map_err(io)?;
        File::open(self.objects())
            .and_then(|dir| dir.sync_all())
            .map_err(io)?;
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
        let record = self.record(digest)?;
        let scan = scan_package(&self.content_dir(digest)?)
            .map_err(|error| format!("Mod content {digest} cannot be read: {error}"))?;
        if scan.digest != record.digest || scan.files != record.files {
            return Err(format!(
                "The library copy of '{}' was modified. Remove it and import it again.",
                record.id
            ));
        }
        Ok(())
    }

    /// Removes one version. Refused while a profile or deployment refers to
    /// it. The folder is renamed aside first, so a crash never leaves a
    /// half-deleted version that still looks valid.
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
        fs::set_permissions(&object, fs::Permissions::from_mode(0o700))
            .map_err(|error| error.to_string())?;
        fs::rename(&object, &trash).map_err(|error| error.to_string())?;
        force_remove(&trash).map_err(|error| error.to_string())
    }

    /// Removes interrupted imports and removals. Called at startup, before any
    /// mod operation, under the operation lease.
    pub fn sweep(&self) {
        if let Ok(entries) = fs::read_dir(self.staging()) {
            for entry in entries.flatten() {
                let _ = force_remove(&entry.path());
            }
        }
        if let Ok(entries) = fs::read_dir(&self.root) {
            for entry in entries.flatten() {
                if entry
                    .file_name()
                    .to_str()
                    .is_some_and(|name| name.starts_with(".trash-"))
                {
                    let _ = force_remove(&entry.path());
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
        PackageProblem::CaseCollision { paths } => {
            format!("{} differ only in letter case", paths.join(" and "))
        }
        PackageProblem::InvalidManifest { problems } => {
            format!("vi-mod.json: {}", problems.join("; "))
        }
        PackageProblem::NoPlugins => "The folder contains no .dll or .asi plugin".into(),
    });
    format!(
        "This folder cannot be imported: {}{}",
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
fn isolated_copy(source: &Path, target: &Path, expected_size: u64) -> io::Result<String> {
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
        let mut reader = File::open(target)?;
        io::copy(&mut (&mut reader).take(expected_size + 1), &mut sha)?;
    } else {
        let mut buffer = vec![0u8; 256 * 1024];
        let mut total = 0u64;
        loop {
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
fn seal(root: &Path) -> io::Result<()> {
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

/// Deletes a launcher-owned tree that may have been sealed read-only. Links
/// are removed, never followed.
fn force_remove(path: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if meta.is_dir() {
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
        for entry in fs::read_dir(path)? {
            force_remove(&entry?.path())?;
        }
        fs::remove_dir(path)
    } else {
        fs::remove_file(path)
    }
}

fn rename_noreplace(from: &Path, to: &Path) -> io::Result<()> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let from = CString::new(from.as_os_str().as_bytes()).map_err(io::Error::other)?;
    let to = CString::new(to.as_os_str().as_bytes()).map_err(io::Error::other)?;
    if unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            from.as_ptr(),
            libc::AT_FDCWD,
            to.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    } == 0
    {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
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

    #[test]
    fn interrupted_imports_and_removals_are_swept() {
        let data = tempfile::tempdir().unwrap();
        let library = Library::new(data.path());
        let stage = data.path().join("mods/staging/import-crashed/content");
        write(&stage, "a.asi", b"x");
        fs::set_permissions(&stage, fs::Permissions::from_mode(0o500)).unwrap();
        let trash = data.path().join("mods/.trash-abc-1");
        write(&trash, "f", b"x");
        fs::set_permissions(&trash, fs::Permissions::from_mode(0o500)).unwrap();
        let (_temp, folder) = package("overlay");
        let kept = import(&library, &folder);
        library.sweep();
        assert!(!data.path().join("mods/staging/import-crashed").exists());
        assert!(!trash.exists());
        library.verify(&kept.digest).unwrap();
    }
}

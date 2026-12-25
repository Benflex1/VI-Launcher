//! Shared archive extraction for runtime lifecycle (C02) and mod import (M02).
//!
//! One extractor, one policy. Every entry is normalised and checked before a
//! byte is written:
//!
//! - only regular files and directories; links, hard links, devices, FIFOs
//!   and unknown entry types are rejected;
//! - names must be valid UTF-8, relative, free of `..`, root or prefix
//!   components, backslashes and control characters;
//! - duplicate entries and path collisions are rejected, including a file
//!   that shadows a directory (`a` then `a/b`) and, when the policy asks for
//!   Windows semantics, names that differ only in letter case;
//! - entry count, depth, path length, per-file size and total size are
//!   bounded, and sizes are measured from the bytes actually written, so an
//!   archive that lies about its sizes is rejected;
//! - files are created with `O_EXCL`, so nothing that already exists in the
//!   destination is ever replaced;
//! - extraction is cancellable between entries and between 1 MiB chunks.
//!
//! The destination must be an empty directory the caller owns, normally a
//! [`crate::staging::StagingDir`]. On error its contents are unspecified and
//! the caller discards it; nothing outside the destination is touched. Nothing
//! is ever executed.

use crate::cancel::CancelToken;
use flate2::read::GzDecoder;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Component, Path, PathBuf};
use tar::{Archive, EntryType};

/// Resource bounds for one extraction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub max_entries: u64,
    pub max_file_bytes: u64,
    pub max_total_bytes: u64,
    pub max_depth: usize,
    pub max_path_bytes: usize,
}

impl Limits {
    /// Runtime release archives (C02).
    pub const RUNTIME: Self = Self {
        max_entries: 100_000,
        max_file_bytes: 2 * 1024 * 1024 * 1024,
        max_total_bytes: 2 * 1024 * 1024 * 1024,
        max_depth: 32,
        max_path_bytes: 4096,
    };
    /// Mod packages (M02); matches `docs/MOD-MANAGEMENT-DESIGN.md`.
    pub const MOD: Self = Self {
        max_entries: 16_384,
        max_file_bytes: 1024 * 1024 * 1024,
        max_total_bytes: 2 * 1024 * 1024 * 1024,
        max_depth: 8,
        max_path_bytes: 1024,
    };
}

/// How names are compared for collisions: byte-exact for runtime packages,
/// case-insensitive for mods.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Collisions {
    /// Byte-exact names (Linux semantics).
    Exact,
    /// ASCII case-insensitive names. Use for content consumed by a Windows
    /// runtime, where `A.dll` and `a.dll` are the same file.
    CaseInsensitive,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Policy {
    pub limits: Limits,
    pub collisions: Collisions,
}

impl Policy {
    pub const RUNTIME: Self = Self {
        limits: Limits::RUNTIME,
        collisions: Collisions::Exact,
    };
    pub const MOD: Self = Self {
        limits: Limits::MOD,
        collisions: Collisions::CaseInsensitive,
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Zip,
    TarGz,
}

impl Format {
    /// Chooses the format from the file name; content is still validated.
    pub fn from_name(name: &str) -> Option<Self> {
        let name = name.to_ascii_lowercase();
        if name.ends_with(".zip") {
            Some(Self::Zip)
        } else if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
            Some(Self::TarGz)
        } else {
            None
        }
    }
}

#[derive(Debug)]
pub enum ArchiveError {
    Io(io::Error),
    Unsupported(String),
    Malformed(String),
    Unsafe(String),
    Collision(String),
    Limit(String),
    Cancelled,
}

impl std::fmt::Display for ArchiveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) if error.raw_os_error() == Some(libc::ENOSPC) => {
                f.write_str("Not enough disk space to extract the archive")
            }
            Self::Io(error) => write!(f, "Cannot extract the archive: {error}"),
            Self::Unsupported(detail)
            | Self::Malformed(detail)
            | Self::Unsafe(detail)
            | Self::Collision(detail)
            | Self::Limit(detail) => f.write_str(detail),
            Self::Cancelled => f.write_str(crate::cancel::CANCELLED),
        }
    }
}

impl From<io::Error> for ArchiveError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<ArchiveError> for String {
    fn from(error: ArchiveError) -> Self {
        error.to_string()
    }
}

/// One extracted regular file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtractedFile {
    /// Normalised relative path with `/` separators.
    pub path: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// Regular files in archive order.
    pub files: Vec<ExtractedFile>,
    /// Explicit and implied directories, sorted.
    pub directories: Vec<String>,
    pub total_bytes: u64,
}

/// Normalises one entry name. Returns `None` for the archive root (`./`).
pub fn entry_path(raw: &str, limits: &Limits) -> Result<Option<String>, ArchiveError> {
    if raw.len() > limits.max_path_bytes {
        return Err(ArchiveError::Limit(format!(
            "An archive entry name is longer than {} bytes",
            limits.max_path_bytes
        )));
    }
    if raw.contains('\\') || raw.chars().any(char::is_control) {
        return Err(ArchiveError::Unsafe(format!(
            "Unsafe characters in archive entry: {}",
            raw.escape_debug()
        )));
    }
    let mut parts = Vec::new();
    for component in Path::new(raw).components() {
        match component {
            Component::Normal(part) => {
                parts.push(part.to_str().ok_or_else(|| {
                    ArchiveError::Unsafe("Archive entry name is not UTF-8".into())
                })?)
            }
            Component::CurDir => {}
            Component::ParentDir => {
                return Err(ArchiveError::Unsafe(format!(
                    "Path traversal is not allowed: {raw}"
                )));
            }
            Component::RootDir | Component::Prefix(_) => {
                return Err(ArchiveError::Unsafe(format!(
                    "Absolute archive entry is not allowed: {raw}"
                )));
            }
        }
    }
    if parts.len() > limits.max_depth {
        return Err(ArchiveError::Limit(format!(
            "An archive entry is nested deeper than {} folders",
            limits.max_depth
        )));
    }
    Ok((!parts.is_empty()).then(|| parts.join("/")))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    File,
    /// Created because a file below it was listed.
    ImpliedDir,
    ExplicitDir,
}

/// Tracks every name seen so duplicates and shadowing are rejected.
struct Namespace {
    collisions: Collisions,
    seen: BTreeMap<String, (Kind, String)>,
}

impl Namespace {
    fn key(&self, path: &str) -> String {
        match self.collisions {
            Collisions::Exact => path.to_owned(),
            Collisions::CaseInsensitive => path.to_ascii_lowercase(),
        }
    }

    fn claim(&mut self, path: &str, kind: Kind) -> Result<(), ArchiveError> {
        // Every ancestor must be (or become) a directory.
        let parts: Vec<&str> = path.split('/').collect();
        for depth in 1..parts.len() {
            let ancestor = parts[..depth].join("/");
            let key = self.key(&ancestor);
            match self.seen.get(&key) {
                Some((Kind::File, original)) => {
                    return Err(ArchiveError::Collision(format!(
                        "{path} is inside {original}, which the archive also lists as a file"
                    )));
                }
                // Case-insensitive policies also compare folder spellings:
                // "Data/a" next to "data/b" would be two folders on Linux
                // but one on a case-insensitive game filesystem.
                Some((_, original)) if *original != ancestor => {
                    return Err(ArchiveError::Collision(format!(
                        "{ancestor} and {original} would be the same folder"
                    )));
                }
                Some(_) => {}
                None => {
                    self.seen.insert(key, (Kind::ImpliedDir, ancestor));
                }
            }
        }
        let key = self.key(path);
        match (self.seen.get(&key), kind) {
            (None, _) => {
                self.seen.insert(key, (kind, path.to_owned()));
                Ok(())
            }
            (Some((Kind::ImpliedDir, original)), Kind::ExplicitDir) if original == path => {
                self.seen.insert(key, (kind, path.to_owned()));
                Ok(())
            }
            (Some((existing, original)), _) => {
                Err(ArchiveError::Collision(match (existing, kind) {
                    (Kind::File, Kind::File) if original == path => {
                        format!("The archive lists {path} more than once")
                    }
                    (Kind::ExplicitDir, Kind::ExplicitDir) if original == path => {
                        format!("The archive lists folder {path} more than once")
                    }
                    (Kind::File, Kind::File) => {
                        format!("{path} and {original} would be the same file")
                    }
                    (Kind::ImpliedDir | Kind::ExplicitDir, Kind::ExplicitDir) => {
                        format!("{path} and {original} would be the same folder")
                    }
                    _ => format!("{path} is both a file and a folder in the archive"),
                }))
            }
        }
    }
}

#[cfg(test)]
thread_local! {
    /// Test-only fault injection: fail with `ENOSPC` once this many bytes of
    /// file content have been written in the current thread.
    pub(crate) static FAIL_AFTER_BYTES: std::cell::Cell<Option<u64>> =
        const { std::cell::Cell::new(None) };
}

struct Sink<'a> {
    dest: &'a Path,
    policy: Policy,
    cancel: &'a CancelToken,
    names: Namespace,
    report: Report,
    entries: u64,
}

impl Sink<'_> {
    fn count(&mut self) -> Result<(), ArchiveError> {
        self.cancel.check().map_err(|_| ArchiveError::Cancelled)?;
        self.entries += 1;
        if self.entries > self.policy.limits.max_entries {
            return Err(ArchiveError::Limit(format!(
                "The archive has more than {} entries",
                self.policy.limits.max_entries
            )));
        }
        Ok(())
    }

    fn directory(&mut self, raw: &str) -> Result<(), ArchiveError> {
        self.count()?;
        let Some(path) = entry_path(raw, &self.policy.limits)? else {
            return Ok(());
        };
        self.names.claim(&path, Kind::ExplicitDir)?;
        create_dirs(self.dest, &path)
    }

    fn file(
        &mut self,
        raw: &str,
        declared: u64,
        reader: &mut dyn Read,
    ) -> Result<(), ArchiveError> {
        self.count()?;
        let path = entry_path(raw, &self.policy.limits)?
            .ok_or_else(|| ArchiveError::Malformed("An archive file entry has no name".into()))?;
        let limits = self.policy.limits;
        if declared > limits.max_file_bytes {
            return Err(ArchiveError::Limit(format!(
                "{path} is larger than the {} MiB limit",
                limits.max_file_bytes / 1024 / 1024
            )));
        }
        if self.report.total_bytes.saturating_add(declared) > limits.max_total_bytes {
            return Err(ArchiveError::Limit(format!(
                "The archive expands beyond the {} MiB limit",
                limits.max_total_bytes / 1024 / 1024
            )));
        }
        self.names.claim(&path, Kind::File)?;
        if let Some((parent, _)) = path.rsplit_once('/') {
            create_dirs(self.dest, parent)?;
        }
        let mut out = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(self.dest.join(&path))?;
        let mut hash = Sha256::new();
        let mut buffer = vec![0u8; 1024 * 1024];
        let mut written = 0u64;
        let mut limited = reader.take(declared.saturating_add(1));
        loop {
            self.cancel.check().map_err(|_| ArchiveError::Cancelled)?;
            let read = limited.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            written += read as u64;
            if written > declared {
                return Err(ArchiveError::Malformed(format!(
                    "{path} is larger than the archive declares"
                )));
            }
            #[cfg(test)]
            if FAIL_AFTER_BYTES.with(|limit| {
                limit
                    .get()
                    .is_some_and(|limit| self.report.total_bytes + written > limit)
            }) {
                return Err(io::Error::from_raw_os_error(libc::ENOSPC).into());
            }
            out.write_all(&buffer[..read])?;
            hash.update(&buffer[..read]);
        }
        if written != declared {
            return Err(ArchiveError::Malformed(format!(
                "{path} is truncated in the archive"
            )));
        }
        out.sync_all()?;
        self.report.total_bytes += written;
        self.report.files.push(ExtractedFile {
            path,
            size: written,
            sha256: format!("{:x}", hash.finalize()),
        });
        Ok(())
    }
}

/// Creates each missing component below `dest`, refusing anything that is not
/// a real directory (no symlink is ever followed).
fn create_dirs(dest: &Path, relative: &str) -> Result<(), ArchiveError> {
    let mut current = dest.to_path_buf();
    for part in relative.split('/') {
        current.push(part);
        match fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.is_dir() => {}
            Ok(_) => {
                return Err(ArchiveError::Collision(format!(
                    "{relative} collides with an existing entry"
                )));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                fs::create_dir(&current)?;
            }
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

/// Older Windows programs write `\` between the folders of a ZIP. Content for
/// a Windows runtime cannot mean anything else by it, so it is read as `/`
/// before any check; a drive letter stays refused.
fn windows_name(raw: String) -> Result<String, ArchiveError> {
    if !raw.contains('\\') {
        return Ok(raw);
    }
    if raw.contains(':') {
        return Err(ArchiveError::Unsafe(format!(
            "Absolute archive entry is not allowed: {raw}"
        )));
    }
    Ok(raw.replace('\\', "/"))
}

fn extract_zip(archive: &Path, sink: &mut Sink) -> Result<(), ArchiveError> {
    let file = File::open(archive)?;
    let mut zip = zip::ZipArchive::new(file)
        .map_err(|error| ArchiveError::Malformed(format!("Invalid ZIP archive: {error}")))?;
    if zip.len() as u64 > sink.policy.limits.max_entries {
        return Err(ArchiveError::Limit(format!(
            "The archive has more than {} entries",
            sink.policy.limits.max_entries
        )));
    }
    for index in 0..zip.len() {
        let mut entry = zip
            .by_index(index)
            .map_err(|error| ArchiveError::Malformed(format!("Invalid ZIP entry: {error}")))?;
        let raw: String = entry
            .name()
            .map_err(|error| ArchiveError::Malformed(format!("Invalid ZIP entry name: {error}")))?
            .to_string();
        let raw = match sink.policy.collisions {
            Collisions::CaseInsensitive => windows_name(raw)?,
            Collisions::Exact => raw,
        };
        if let Some(mode) = entry.unix_mode() {
            let kind = mode & 0o170000;
            if kind != 0 && kind != 0o100000 && kind != 0o040000 {
                return Err(ArchiveError::Unsafe(format!(
                    "Links and special files are not allowed: {raw}"
                )));
            }
        }
        if entry.is_dir() || raw.ends_with('/') {
            sink.directory(&raw)?;
        } else {
            let size = entry.size();
            sink.file(&raw, size, &mut entry)?;
        }
    }
    Ok(())
}

fn extract_targz(archive: &Path, sink: &mut Sink) -> Result<(), ArchiveError> {
    let mut tar = Archive::new(GzDecoder::new(File::open(archive)?));
    let entries = tar
        .entries()
        .map_err(|error| ArchiveError::Malformed(format!("Invalid archive: {error}")))?;
    for entry in entries {
        let mut entry = entry
            .map_err(|error| ArchiveError::Malformed(format!("Invalid archive entry: {error}")))?;
        let raw = {
            let bytes = entry.path_bytes();
            std::str::from_utf8(&bytes)
                .map_err(|_| ArchiveError::Unsafe("Archive entry name is not UTF-8".into()))?
                .to_owned()
        };
        match entry.header().entry_type() {
            EntryType::Regular | EntryType::Continuous => {
                let size = entry
                    .header()
                    .size()
                    .map_err(|error| ArchiveError::Malformed(error.to_string()))?;
                sink.file(&raw, size, &mut entry)?;
            }
            EntryType::Directory => sink.directory(&raw)?,
            _ => {
                return Err(ArchiveError::Unsafe(format!(
                    "Links and special files are not allowed: {raw}"
                )));
            }
        }
    }
    Ok(())
}

/// Extracts `archive` into the empty directory `dest` under `policy`.
pub fn extract(
    archive: &Path,
    format: Format,
    dest: &Path,
    policy: Policy,
    cancel: &CancelToken,
) -> Result<Report, ArchiveError> {
    let metadata = fs::symlink_metadata(dest)?;
    if !metadata.is_dir() || fs::read_dir(dest)?.next().is_some() {
        return Err(ArchiveError::Unsafe(
            "The extraction destination must be an empty folder".into(),
        ));
    }
    let mut sink = Sink {
        dest,
        policy,
        cancel,
        names: Namespace {
            collisions: policy.collisions,
            seen: BTreeMap::new(),
        },
        report: Report::default(),
        entries: 0,
    };
    match format {
        Format::Zip => extract_zip(archive, &mut sink)?,
        Format::TarGz => extract_targz(archive, &mut sink)?,
    }
    let mut report = sink.report;
    report.directories = sink
        .names
        .seen
        .into_values()
        .filter(|(kind, _)| *kind != Kind::File)
        .map(|(_, path)| path)
        .collect();
    report.directories.sort();
    Ok(report)
}

/// Resolves `relative` below `root` component by component without following
/// links. Every existing component must be a real directory (the last may be
/// missing or a regular file). Use this instead of `canonicalize` for any
/// destination the launcher will write.
pub fn resolve_below(root: &Path, relative: &str) -> Result<PathBuf, String> {
    let normalised = entry_path(relative, &Limits::RUNTIME)
        .map_err(String::from)?
        .ok_or("An empty destination path is not allowed")?;
    let parts: Vec<&str> = normalised.split('/').collect();
    let mut current = root.to_path_buf();
    for (index, part) in parts.iter().enumerate() {
        current.push(part);
        match fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(format!("{normalised} passes through a link"));
            }
            Ok(metadata) if index + 1 < parts.len() && !metadata.is_dir() => {
                return Err(format!("{normalised} passes through a file"));
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.to_string()),
        }
    }
    Ok(current)
}

/// Validates an archive entry path and returns the safe relative destination.
/// Rejects absolute paths, `..` traversal, Windows prefixes and root components.
pub fn validate_entry_path(path: &Path) -> Result<PathBuf, String> {
    use std::path::Component;
    if path.is_absolute() {
        return Err(format!("Unsafe absolute path: {}", path.display()));
    }
    for component in path.components() {
        match component {
            Component::Normal(_) => {}
            Component::ParentDir => {
                return Err(format!("Path traversal is not allowed: {}", path.display()));
            }
            Component::RootDir | Component::Prefix(_) => {
                return Err(format!("Unsafe path component: {}", path.display()));
            }
            Component::CurDir => {}
        }
    }
    Ok(path.to_path_buf())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::Cursor;

    pub(crate) fn zip_bytes(entries: &[(&str, Option<&[u8]>)]) -> Vec<u8> {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, body) in entries {
            let options = zip::write::SimpleFileOptions::default();
            match body {
                Some(body) => {
                    writer.start_file(*name, options).unwrap();
                    writer.write_all(body).unwrap();
                }
                None => writer.add_directory(*name, options).unwrap(),
            }
        }
        writer.finish().unwrap().into_inner()
    }

    pub(crate) fn targz_bytes(entries: &[(&str, EntryType, &[u8])]) -> Vec<u8> {
        let mut builder = tar::Builder::new(Vec::new());
        for (name, kind, body) in entries {
            let mut header = tar::Header::new_gnu();
            header.set_entry_type(*kind);
            header.set_size(body.len() as u64);
            header.set_mode(0o644);
            // Write the raw name so unsafe names reach the extractor.
            let bytes = name.as_bytes();
            header.as_old_mut().name[..bytes.len()].copy_from_slice(bytes);
            if *kind == EntryType::Symlink {
                header.set_link_name("/etc/passwd").unwrap();
            }
            header.set_cksum();
            builder.append(&header, *body).unwrap();
        }
        let tar = builder.into_inner().unwrap();
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        gz.write_all(&tar).unwrap();
        gz.finish().unwrap()
    }

    fn run(
        bytes: &[u8],
        format: Format,
        policy: Policy,
    ) -> (tempfile::TempDir, Result<Report, ArchiveError>) {
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("input");
        fs::write(&archive, bytes).unwrap();
        let dest = temp.path().join("out");
        fs::create_dir(&dest).unwrap();
        let result = extract(&archive, format, &dest, policy, &CancelToken::new());
        (temp, result)
    }

    #[test]
    fn extracts_files_with_digests_and_directories() {
        let bytes = zip_bytes(&[
            ("pkg/", None),
            ("pkg/a.txt", Some(b"alpha")),
            ("pkg/sub/b.bin", Some(b"\x00\x01")),
        ]);
        let (temp, result) = run(&bytes, Format::Zip, Policy::RUNTIME);
        let report = result.unwrap();
        assert_eq!(report.total_bytes, 7);
        assert_eq!(report.directories, ["pkg", "pkg/sub"]);
        assert_eq!(report.files[0].path, "pkg/a.txt");
        assert_eq!(
            report.files[0].sha256,
            format!("{:x}", Sha256::digest(b"alpha"))
        );
        assert_eq!(
            fs::read(temp.path().join("out/pkg/sub/b.bin")).unwrap(),
            b"\x00\x01"
        );
    }

    #[test]
    fn tar_gz_is_supported_and_links_are_rejected() {
        let ok = targz_bytes(&[
            ("dir/", EntryType::Directory, b""),
            ("dir/f", EntryType::Regular, b"x"),
        ]);
        assert_eq!(
            run(&ok, Format::TarGz, Policy::RUNTIME)
                .1
                .unwrap()
                .files
                .len(),
            1
        );
        for kind in [
            EntryType::Symlink,
            EntryType::Link,
            EntryType::Fifo,
            EntryType::Char,
        ] {
            let bad = targz_bytes(&[("evil", kind, b"")]);
            assert!(
                matches!(
                    run(&bad, Format::TarGz, Policy::RUNTIME).1,
                    Err(ArchiveError::Unsafe(_))
                ),
                "{kind:?}"
            );
        }
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        writer
            .add_symlink(
                "link",
                "/etc/passwd",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
        let link = writer.finish().unwrap().into_inner();
        assert!(matches!(
            run(&link, Format::Zip, Policy::RUNTIME).1,
            Err(ArchiveError::Unsafe(_))
        ));
    }

    #[test]
    fn a_mod_packed_with_backslashes_is_unpacked_and_checked_like_any_other() {
        let zip = |names: &[&str]| {
            let entries: Vec<_> = names.iter().map(|name| (*name, Some(&b"x"[..]))).collect();
            zip_bytes(&entries)
        };
        let (_dest, report) = run(
            &zip(&["mods\\a.dll", "mods\\data\\b.txt"]),
            Format::Zip,
            Policy::MOD,
        );
        let files: Vec<_> = report.unwrap().files.into_iter().map(|f| f.path).collect();
        assert_eq!(files, ["mods/a.dll", "mods/data/b.txt"]);
        for name in ["a\\..\\..\\b", "\\etc\\b", "C:\\b", "\\\\server\\b"] {
            let result = run(&zip(&[name]), Format::Zip, Policy::MOD).1;
            assert!(matches!(result, Err(ArchiveError::Unsafe(_))), "{name}");
        }
        let twice = run(
            &zip(&["mods\\a.dll", "mods/A.dll"]),
            Format::Zip,
            Policy::MOD,
        )
        .1;
        assert!(matches!(twice, Err(ArchiveError::Collision(_))));
        let runtime = run(&zip(&["app\\a.dll"]), Format::Zip, Policy::RUNTIME).1;
        assert!(matches!(runtime, Err(ArchiveError::Unsafe(_))));
    }

    #[test]
    fn traversal_absolute_and_odd_names_are_rejected() {
        for name in [
            "../escape",
            "a/../../escape",
            "/etc/passwd",
            "a\\..\\b",
            "bell\u{7}",
        ] {
            let bytes = targz_bytes(&[(name, EntryType::Regular, b"x")]);
            assert!(
                matches!(
                    run(&bytes, Format::TarGz, Policy::RUNTIME).1,
                    Err(ArchiveError::Unsafe(_))
                ),
                "{name}"
            );
        }
        assert_eq!(
            entry_path("./a//b/./c", &Limits::RUNTIME)
                .unwrap()
                .as_deref(),
            Some("a/b/c")
        );
        assert_eq!(entry_path("./", &Limits::RUNTIME).unwrap(), None);
    }

    #[test]
    fn duplicates_and_collisions_are_rejected() {
        let dup = targz_bytes(&[
            ("a", EntryType::Regular, b"1"),
            ("a", EntryType::Regular, b"2"),
        ]);
        assert!(
            matches!(run(&dup, Format::TarGz, Policy::RUNTIME).1, Err(ArchiveError::Collision(m)) if m.contains("more than once"))
        );
        let shadow = targz_bytes(&[
            ("a", EntryType::Regular, b"1"),
            ("a/b", EntryType::Regular, b"2"),
        ]);
        assert!(matches!(
            run(&shadow, Format::TarGz, Policy::RUNTIME).1,
            Err(ArchiveError::Collision(_))
        ));
        let reverse = targz_bytes(&[
            ("a/b", EntryType::Regular, b"1"),
            ("a", EntryType::Regular, b"2"),
        ]);
        assert!(matches!(
            run(&reverse, Format::TarGz, Policy::RUNTIME).1,
            Err(ArchiveError::Collision(_))
        ));
        let dir_twice = targz_bytes(&[
            ("d/", EntryType::Directory, b""),
            ("d/", EntryType::Directory, b""),
        ]);
        assert!(matches!(
            run(&dir_twice, Format::TarGz, Policy::RUNTIME).1,
            Err(ArchiveError::Collision(_))
        ));
        // A folder implied by a file and then listed explicitly is normal.
        let implied = targz_bytes(&[
            ("d/f", EntryType::Regular, b"1"),
            ("d/", EntryType::Directory, b""),
        ]);
        assert!(run(&implied, Format::TarGz, Policy::RUNTIME).1.is_ok());
        let case = targz_bytes(&[
            ("Mod.dll", EntryType::Regular, b"1"),
            ("mod.DLL", EntryType::Regular, b"2"),
        ]);
        assert!(run(&case, Format::TarGz, Policy::RUNTIME).1.is_ok());
        assert!(
            matches!(run(&case, Format::TarGz, Policy::MOD).1, Err(ArchiveError::Collision(m)) if m.contains("same file"))
        );
        // Folder spellings are compared too, implied or explicit.
        for entries in [
            vec![
                ("Data/a.ini", EntryType::Regular, &b"1"[..]),
                ("data/b.ini", EntryType::Regular, b"2"),
            ],
            vec![
                ("Data/", EntryType::Directory, &b""[..]),
                ("data/", EntryType::Directory, b""),
            ],
            vec![
                ("Data/a.ini", EntryType::Regular, &b"1"[..]),
                ("data/", EntryType::Directory, b""),
            ],
        ] {
            let bytes = targz_bytes(&entries);
            assert!(run(&bytes, Format::TarGz, Policy::RUNTIME).1.is_ok());
            assert!(
                matches!(run(&bytes, Format::TarGz, Policy::MOD).1, Err(ArchiveError::Collision(m)) if m.contains("same folder")),
                "{entries:?}"
            );
        }
        // The same spelling repeated in paths is not a collision.
        let same = targz_bytes(&[
            ("Data/a.ini", EntryType::Regular, b"1"),
            ("Data/b.ini", EntryType::Regular, b"2"),
            ("Data/", EntryType::Directory, b""),
        ]);
        assert!(run(&same, Format::TarGz, Policy::MOD).1.is_ok());
    }

    #[test]
    fn resource_limits_are_enforced() {
        let tight = Policy {
            limits: Limits {
                max_entries: 2,
                max_file_bytes: 4,
                max_total_bytes: 6,
                max_depth: 2,
                max_path_bytes: 16,
            },
            collisions: Collisions::Exact,
        };
        let cases: [(&str, Vec<u8>); 5] = [
            (
                "entries",
                targz_bytes(&[
                    ("a", EntryType::Regular, b""),
                    ("b", EntryType::Regular, b""),
                    ("c", EntryType::Regular, b""),
                ]),
            ),
            ("file", targz_bytes(&[("a", EntryType::Regular, b"12345")])),
            (
                "total",
                targz_bytes(&[
                    ("a", EntryType::Regular, b"1234"),
                    ("b", EntryType::Regular, b"123"),
                ]),
            ),
            ("depth", targz_bytes(&[("a/b/c", EntryType::Regular, b"")])),
            (
                "path",
                targz_bytes(&[("abcdefghijklmnopq", EntryType::Regular, b"")]),
            ),
        ];
        for (label, bytes) in cases {
            assert!(
                matches!(
                    run(&bytes, Format::TarGz, tight).1,
                    Err(ArchiveError::Limit(_))
                ),
                "{label}"
            );
        }
    }

    #[test]
    fn a_zip_that_lies_about_sizes_is_rejected() {
        let mut bytes = zip_bytes(&[("a.txt", Some(b"hello world"))]);
        // Patch the central-directory uncompressed size (stored entry) down to 3.
        let cd = bytes.windows(4).rposition(|w| w == b"PK\x01\x02").unwrap();
        bytes[cd + 24..cd + 28].copy_from_slice(&3u32.to_le_bytes());
        let lfh = bytes.windows(4).position(|w| w == b"PK\x03\x04").unwrap();
        bytes[lfh + 22..lfh + 26].copy_from_slice(&3u32.to_le_bytes());
        let result = run(&bytes, Format::Zip, Policy::RUNTIME).1;
        assert!(result.is_err(), "lying archive extracted: {result:?}");
    }

    #[test]
    fn destination_must_be_empty_and_existing_files_are_never_replaced() {
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("a.tar.gz");
        fs::write(&archive, targz_bytes(&[("a", EntryType::Regular, b"1")])).unwrap();
        let dest = temp.path().join("out");
        fs::create_dir(&dest).unwrap();
        fs::write(dest.join("keep"), b"mine").unwrap();
        assert!(matches!(
            extract(
                &archive,
                Format::TarGz,
                &dest,
                Policy::RUNTIME,
                &CancelToken::new()
            ),
            Err(ArchiveError::Unsafe(_))
        ));
        assert_eq!(fs::read(dest.join("keep")).unwrap(), b"mine");
    }

    #[test]
    fn cancellation_and_disk_full_stop_extraction() {
        let bytes = targz_bytes(&[("a", EntryType::Regular, b"12345678")]);
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("a.tar.gz");
        fs::write(&archive, &bytes).unwrap();
        let dest = temp.path().join("out");
        fs::create_dir(&dest).unwrap();
        let cancel = CancelToken::new();
        cancel.cancel();
        assert!(matches!(
            extract(&archive, Format::TarGz, &dest, Policy::RUNTIME, &cancel),
            Err(ArchiveError::Cancelled)
        ));

        FAIL_AFTER_BYTES.with(|limit| limit.set(Some(4)));
        let (_temp, result) = run(&bytes, Format::TarGz, Policy::RUNTIME);
        FAIL_AFTER_BYTES.with(|limit| limit.set(None));
        let error = result.unwrap_err();
        assert!(error.to_string().contains("disk space"), "{error}");
    }

    #[test]
    fn resolve_below_never_follows_links() {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir(temp.path().join("real")).unwrap();
        std::os::unix::fs::symlink("/tmp", temp.path().join("link")).unwrap();
        fs::write(temp.path().join("file"), b"").unwrap();
        assert_eq!(
            resolve_below(temp.path(), "real/new").unwrap(),
            temp.path().join("real/new")
        );
        assert!(
            resolve_below(temp.path(), "link/x")
                .unwrap_err()
                .contains("link")
        );
        assert!(resolve_below(temp.path(), "link").is_err());
        assert!(
            resolve_below(temp.path(), "file/x")
                .unwrap_err()
                .contains("file")
        );
        assert!(resolve_below(temp.path(), "../x").is_err());
        assert!(resolve_below(temp.path(), "").is_err());
    }
}

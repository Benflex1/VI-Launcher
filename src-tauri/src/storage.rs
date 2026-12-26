use crate::cancel::CancelToken;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::ffi::CString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

pub fn json<T: DeserializeOwned>(path: &Path) -> io::Result<T> {
    let file = regular_file(path)?;
    if file.metadata()?.len() > 2 * 1024 * 1024 {
        return Err(io::Error::other("JSON file exceeds the size limit"));
    }
    serde_json::from_reader(file).map_err(io::Error::other)
}

pub fn write_json(path: &Path, value: &impl Serialize) -> io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("Missing parent"))?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    serde_json::to_writer_pretty(&mut tmp, value).map_err(io::Error::other)?;
    tmp.write_all(b"\n")?;
    tmp.as_file().sync_all()?;
    tmp.persist(path)?;
    File::open(parent)?.sync_all()
}

/// Atomically writes private text, like `write_json`.
pub fn write_text(path: &Path, text: &str) -> io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("Missing parent"))?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    tmp.write_all(text.as_bytes())?;
    tmp.as_file().sync_all()?;
    tmp.persist(path)?;
    File::open(parent)?.sync_all()
}

pub fn id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 100
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

pub fn regular_file(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::other("Expected a regular file"));
    }
    Ok(file)
}

pub fn private_dir(path: &Path) -> io::Result<()> {
    fs::create_dir_all(path)?;
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_dir() || metadata.uid() != unsafe { libc::geteuid() } {
        return Err(io::Error::other("Expected an owned app directory"));
    }
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))
}

// Resolve existing ancestors before any part of the mock root is created.
fn projected_path(path: &Path) -> io::Result<PathBuf> {
    for ancestor in path.ancestors() {
        match fs::canonicalize(ancestor) {
            Ok(base) => {
                let suffix = path.strip_prefix(ancestor).map_err(io::Error::other)?;
                if base.is_absolute()
                    && suffix
                        .components()
                        .all(|c| matches!(c, Component::Normal(_)))
                {
                    return Ok(base.join(suffix));
                }
                break;
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::other("Cannot resolve the mock data location"))
}

pub fn check_mock_root(path: &Path, games: &Path) -> io::Result<()> {
    let resolved = projected_path(path)?;
    let games = projected_path(games)?;
    let overlaps = |other: &Path| resolved.starts_with(other) || other.starts_with(&resolved);
    if overlaps(&games)
        || (path
            .file_name()
            .is_some_and(|name| name == "vi-launcher-mock")
            && overlaps(&projected_path(&path.with_file_name("vi-launcher"))?))
    {
        return Err(io::Error::other(
            "Mock data must be separate from real launcher and runtime data",
        ));
    }
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() => check_mock_entries(path, 0),
        Ok(_) => Err(io::Error::other("Expected a real mock data directory")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

fn check_mock_entries(path: &Path, depth: u8) -> io::Result<()> {
    if depth > 64 {
        return Err(io::Error::other("Mock data is nested too deeply"));
    }
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let metadata = entry.metadata()?;
        if metadata.is_dir() {
            check_mock_entries(&entry.path(), depth + 1)?;
        } else if !metadata.is_file() || metadata.nlink() != 1 {
            return Err(io::Error::other(
                "Mock data contains a link or a special file",
            ));
        }
    }
    Ok(())
}

#[derive(Debug)]
pub struct Lock(File);

impl Drop for Lock {
    fn drop(&mut self) {
        // A parallel fork can briefly inherit the open description before exec.
        // Explicit unlock releases the lease when its owner finishes.
        unsafe {
            libc::flock(self.0.as_raw_fd(), libc::LOCK_UN);
        }
    }
}

pub fn lock(path: &Path) -> io::Result<Lock> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(path)?;
    let m = file.metadata()?;
    if !m.is_file() || m.uid() != unsafe { libc::geteuid() } {
        return Err(io::Error::other("Unsafe lock file"));
    }
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(Lock(file))
}

pub fn socket(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|m| m.file_type().is_socket())
}

/// The canonical form of `path`, or `path` itself when it cannot be
/// resolved (for example before it exists). Backups record their source
/// this way, so paths compared with a recorded root go through it too.
pub fn canonical_or_given(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

pub fn checked_dir(root: &Path, relative: &Path) -> io::Result<PathBuf> {
    let mut cursor = root.to_path_buf();
    if !fs::symlink_metadata(&cursor)?.is_dir() {
        return Err(io::Error::other("Unsafe directory root"));
    }
    for component in relative.components() {
        let Component::Normal(name) = component else {
            return Err(io::Error::other("Invalid relative directory"));
        };
        cursor.push(name);
        if !fs::symlink_metadata(&cursor)?.is_dir() {
            return Err(io::Error::other(
                "Directory is missing or is a symbolic link",
            ));
        }
    }
    Ok(cursor)
}

/// [`checked_dir`], making what is missing below `root` one level at a time, so
/// a link can never redirect it.
pub fn ensure_dir(root: &Path, relative: &Path) -> io::Result<PathBuf> {
    let mut cursor = root.to_path_buf();
    if !fs::symlink_metadata(&cursor)?.is_dir() {
        return Err(io::Error::other("Unsafe directory root"));
    }
    for component in relative.components() {
        let Component::Normal(name) = component else {
            return Err(io::Error::other("Invalid relative directory"));
        };
        cursor.push(name);
        match fs::symlink_metadata(&cursor) {
            Ok(metadata) if metadata.is_dir() => {}
            Ok(_) => return Err(io::Error::other("Unsafe save directory")),
            Err(error) if error.kind() == io::ErrorKind::NotFound => fs::create_dir(&cursor)?,
            Err(error) => return Err(error),
        }
    }
    Ok(cursor)
}

#[derive(Default, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Inventory {
    pub files: u32,
    pub bytes: u64,
}

fn walk(
    source: &Path,
    target: Option<&Path>,
    inventory: &mut Inventory,
    depth: u8,
) -> io::Result<()> {
    if depth > 24 || !fs::symlink_metadata(source)?.is_dir() {
        return Err(io::Error::other("Unexpected save directory"));
    }
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let destination = target.map(|dir| dir.join(entry.file_name()));
        let kind = entry.file_type()?;
        if kind.is_dir() {
            if let Some(path) = &destination {
                fs::create_dir(path)?;
            }
            walk(&entry.path(), destination.as_deref(), inventory, depth + 1)?;
            if let Some(path) = &destination {
                File::open(path)?.sync_all()?;
            }
        } else if kind.is_file() {
            let file = regular_file(&entry.path())?;
            let size = file.metadata()?.len();
            inventory.files += 1;
            inventory.bytes = inventory
                .bytes
                .checked_add(size)
                .ok_or_else(|| io::Error::other("Backup overflow"))?;
            if inventory.files > 20_000 || inventory.bytes > 2 * 1024 * 1024 * 1024 {
                return Err(io::Error::other("Save tree exceeds backup limits"));
            }
            if let Some(path) = destination {
                let mut out = OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .mode(0o600)
                    .open(path)?;
                let written = io::copy(&mut file.take(size.saturating_add(1)), &mut out)?;
                if written != size {
                    return Err(io::Error::other("Save file changed while copying"));
                }
                out.sync_all()?;
            }
        } else {
            return Err(io::Error::other(
                "Save trees must contain only regular files and directories",
            ));
        }
    }
    Ok(())
}

pub fn inventory(source: &Path) -> io::Result<Inventory> {
    let mut stats = Inventory::default();
    walk(source, None, &mut stats, 0)?;
    Ok(stats)
}

/// Current save-backup metadata schema. Older metadata omits the version.
pub const BACKUP_VERSION: u32 = 1;

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Backup {
    #[serde(default = "legacy_backup_version")]
    pub version: u32,
    pub id: String,
    pub profile: String,
    pub created: u64,
    pub reason: String,
    /// What the user calls it. A backup with a name is never pruned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub inventory: Inventory,
    #[serde(default)]
    pub digest: Option<String>,
    /// Absolute save profile this snapshot came from. Newer snapshots carry it
    /// so a restore can refuse a profile from another installation that happens
    /// to share the same profile name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root: Option<String>,
}

impl Backup {
    fn automatic(&self) -> bool {
        [BEFORE_SESSION, AFTER_SESSION].contains(&self.reason.as_str())
    }
}

/// A name the user typed for a backup; an empty one is none.
pub fn backup_name(typed: &str) -> Result<Option<String>, String> {
    const MOST: usize = 80;
    let name = typed.trim();
    if name.chars().count() > MOST || name.chars().any(char::is_control) {
        return Err(format!("Choose a name of at most {MOST} characters"));
    }
    Ok((!name.is_empty()).then(|| name.to_owned()))
}

/// Gives a backup a name, or takes it away.
pub fn name_backup(app: &Path, key: &str, name: Option<String>) -> io::Result<Backup> {
    let (base, mut backup) = own_backup(app, key)?;
    backup.name = name;
    write_json(&base.join("metadata.json"), &backup)?;
    Ok(backup)
}

fn legacy_backup_version() -> u32 {
    1
}

fn read_backup(base: &Path) -> io::Result<Backup> {
    let backup: Backup = json(&base.join("metadata.json"))?;
    if backup.version > BACKUP_VERSION {
        return Err(io::Error::other(format!(
            "Backup {} uses metadata schema {}; this launcher supports up to {}. The backup was not changed.",
            backup.id, backup.version, BACKUP_VERSION
        )));
    }
    Ok(backup)
}

pub fn backups(app: &Path) -> Vec<Backup> {
    let Ok(items) = fs::read_dir(app.join("backups")) else {
        return vec![];
    };
    let mut items: Vec<Backup> = items
        .flatten()
        .filter_map(|entry| {
            if !entry.file_type().ok()?.is_dir() {
                return None;
            }
            let backup = read_backup(&entry.path()).ok()?;
            (entry.file_name().to_str()? == backup.id && id(&backup.id)).then_some(backup)
        })
        .collect();
    items.sort_by(|a, b| b.created.cmp(&a.created).then_with(|| b.id.cmp(&a.id)));
    items
}

pub(crate) fn tree_digest(path: &Path) -> io::Result<String> {
    tree_digest_until(path, &CancelToken::new())
}

pub(crate) fn tree_digest_until(path: &Path, cancel: &CancelToken) -> io::Result<String> {
    use sha2::{Digest, Sha256};
    fn feed(path: &Path, hash: &mut Sha256, depth: u8, cancel: &CancelToken) -> io::Result<()> {
        if depth > 24 || !fs::symlink_metadata(path)?.is_dir() {
            return Err(io::Error::other("Unsafe save snapshot directory"));
        }
        let mut entries = fs::read_dir(path)?.collect::<io::Result<Vec<_>>>()?;
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let name = entry.file_name();
            let bytes = name.as_bytes();
            hash.update((bytes.len() as u64).to_le_bytes());
            hash.update(bytes);
            if entry.file_type()?.is_dir() {
                hash.update([0]);
                feed(&entry.path(), hash, depth + 1, cancel)?;
            } else {
                hash.update([1]);
                let file = regular_file(&entry.path())?;
                let size = file.metadata()?.len();
                hash.update(size.to_le_bytes());
                if io::copy(&mut cancel.watch(file.take(size + 1)), hash)? != size {
                    return Err(io::Error::other("Snapshot changed while hashing"));
                }
            }
        }
        hash.update([255]);
        Ok(())
    }
    let mut hash = Sha256::new();
    feed(path, &mut hash, 0, cancel)?;
    Ok(format!("{:x}", hash.finalize()))
}

/// Backs a profile up before or after a session, unless the last such backup
/// has the same content.
pub fn ensure_session_backup(
    app: &Path,
    source: &Path,
    profile: &str,
    reason: &str,
) -> io::Result<()> {
    let last = backups(app)
        .into_iter()
        .find(|snapshot| snapshot.profile == profile && snapshot.automatic());
    if let Some(snapshot) = last
        && let Some(digest) = snapshot.digest
    {
        // Reuse only an intact, byte-identical snapshot.
        let data = app.join("backups").join(snapshot.id).join("data");
        if tree_digest(source)? == digest && tree_digest(&data).is_ok_and(|hash| hash == digest) {
            return Ok(());
        }
    }
    backup(app, source, profile, reason).map(|_| ())
}

pub fn backup(app: &Path, source: &Path, profile: &str, reason: &str) -> io::Result<Backup> {
    backup_named(app, source, profile, reason, None)
}

pub fn backup_named(
    app: &Path,
    source: &Path,
    profile: &str,
    reason: &str,
    name: Option<String>,
) -> io::Result<Backup> {
    let root = app.join("backups");
    private_dir(&root)?;
    let temp = tempfile::Builder::new()
        .prefix(".stage-")
        .tempdir_in(&root)?;
    let data = temp.path().join("data");
    fs::create_dir(&data)?;
    let mut inventory = Inventory::default();
    walk(source, Some(&data), &mut inventory, 0)?;
    File::open(&data)?.sync_all()?;
    let created = now();
    let suffix = temp
        .path()
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .trim_start_matches(".stage-");
    let id = format!("{created}-{suffix}");
    let metadata = Backup {
        version: BACKUP_VERSION,
        id,
        profile: profile.into(),
        created,
        reason: reason.into(),
        name,
        inventory,
        digest: Some(tree_digest(&data)?),
        root: Some(
            fs::canonicalize(source)
                .unwrap_or_else(|_| source.to_path_buf())
                .display()
                .to_string(),
        ),
    };
    write_json(&temp.path().join("metadata.json"), &metadata)?;
    fs::rename(temp.path(), root.join(&metadata.id))?;
    File::open(&root)?.sync_all()?;
    Ok(metadata)
}

/// The reasons of the backups the launcher makes around a session. Only these
/// are pruned.
pub const BEFORE_SESSION: &str = "Before session";
pub const AFTER_SESSION: &str = "After session";
const TRASH_PREFIX: &str = ".trash-";

/// Removes a real directory below `parent`. The directory first moves to a hidden trash name,
/// so an interrupted removal never leaves a half-deleted entry that looks valid.
pub fn remove_tree(parent: &Path, name: &str) -> io::Result<()> {
    if !id(name) || !fs::symlink_metadata(parent)?.is_dir() {
        return Err(io::Error::other("Unsafe removal target"));
    }
    if !fs::symlink_metadata(parent.join(name))?.is_dir() {
        return Err(io::Error::other("Expected a real directory"));
    }
    let trash = parent.join(format!("{TRASH_PREFIX}{name}"));
    fs::rename(parent.join(name), &trash)?;
    File::open(parent)?.sync_all()?;
    // std's remove_dir_all never follows symbolic links.
    fs::remove_dir_all(&trash)
}

/// Finishes removals that a crash or power loss interrupted.
pub fn sweep_trash(parent: &Path) {
    let Ok(entries) = fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if name
            .to_str()
            .and_then(|name| name.strip_prefix(TRASH_PREFIX))
            .is_some_and(id)
            && entry.file_type().is_ok_and(|kind| kind.is_dir())
        {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

fn sweep_staging(parent: &Path, prefix: &str) {
    let Ok(entries) = fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if !name.starts_with(prefix) {
            continue;
        }
        let Ok(metadata) = fs::symlink_metadata(entry.path()) else {
            continue;
        };
        if metadata.is_dir() && metadata.uid() == unsafe { libc::geteuid() } {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// Removes backup staging directories left by a crash during a save backup.
pub fn sweep_backup_staging(app: &Path) {
    sweep_staging(&app.join("backups"), ".stage-");
}

/// Removes restore staging directories left by a crash during a save restore.
/// The caller passes the parent of a configured save profile, never the profile
/// itself. Only directories created by the launcher's restore flow are touched.
pub fn sweep_restore_staging(parent: &Path) {
    sweep_staging(parent, ".vi-restore-");
}

/// Removes temporary audited wrappers and session-name files left by a launcher
/// crash. These are regular files inside the private data directory; the
/// instance lock guarantees no other launcher is using them at startup.
pub fn sweep_session_temp(data: &Path) {
    let Ok(entries) = fs::read_dir(data) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if !(name.starts_with("audited-") || name.starts_with("session-")) {
            continue;
        }
        let Ok(metadata) = fs::symlink_metadata(entry.path()) else {
            continue;
        };
        if metadata.is_file()
            && metadata.uid() == unsafe { libc::geteuid() }
            && metadata.nlink() == 1
        {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// The folder and the description of a backup.
fn own_backup(app: &Path, key: &str) -> io::Result<(PathBuf, Backup)> {
    if !id(key) {
        return Err(io::Error::other("Invalid backup ID"));
    }
    let root = checked_dir(app, Path::new("backups"))?;
    let base = checked_dir(&root, Path::new(key))?;
    let metadata = read_backup(&base)?;
    if metadata.id != key {
        return Err(io::Error::other(
            "Backup metadata does not match the selected snapshot",
        ));
    }
    Ok((base, metadata))
}

pub fn delete_backup(app: &Path, key: &str) -> io::Result<Backup> {
    let (_, metadata) = own_backup(app, key)?;
    remove_tree(&app.join("backups"), key)?;
    Ok(metadata)
}

/// Keeps the newest `keep` automatic snapshots of `profile` and deletes older ones.
/// Manual backups, pre-restore safety copies and backups with a name are never touched.
pub fn prune_automatic(app: &Path, profile: &str, keep: usize) -> io::Result<usize> {
    let stale: Vec<_> = backups(app)
        .into_iter()
        .filter(|backup| backup.profile == profile && backup.automatic() && backup.name.is_none())
        .skip(keep.max(1))
        .collect();
    for backup in &stale {
        delete_backup(app, &backup.id)?;
    }
    Ok(stale.len())
}

#[derive(Default, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    pub bytes: u64,
    pub complete: bool,
}

/// Allocated size of a tree, like `du`. Never follows symbolic links and counts each
/// hard-linked file once across every call that shares `seen`.
pub fn disk_usage(path: &Path, seen: &mut std::collections::HashSet<(u64, u64)>) -> Usage {
    let mut usage = Usage {
        bytes: 0,
        complete: true,
    };
    let mut pending = vec![path.to_path_buf()];
    while let Some(current) = pending.pop() {
        let Ok(metadata) = fs::symlink_metadata(&current) else {
            usage.complete = false;
            continue;
        };
        if !metadata.is_dir()
            && metadata.nlink() > 1
            && !seen.insert((metadata.dev(), metadata.ino()))
        {
            continue;
        }
        usage.bytes = usage.bytes.saturating_add(metadata.blocks() * 512);
        if metadata.is_dir() {
            match fs::read_dir(&current) {
                Ok(entries) => {
                    for entry in entries {
                        match entry {
                            Ok(entry) => pending.push(entry.path()),
                            Err(_) => usage.complete = false,
                        }
                    }
                }
                Err(_) => usage.complete = false,
            }
        }
    }
    usage
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupFile {
    pub name: String,
    pub bytes: u64,
}

pub fn inspect_backup(app: &Path, key: &str) -> io::Result<Vec<BackupFile>> {
    if !id(key) {
        return Err(io::Error::other("Invalid backup ID"));
    }
    let base = checked_dir(app, &Path::new("backups").join(key))?;
    let metadata = read_backup(&base)?;
    if metadata.id != key {
        return Err(io::Error::other(
            "Backup metadata does not match the selected snapshot",
        ));
    }
    let root = checked_dir(&base, Path::new("data"))?;
    let mut pending = vec![root.clone()];
    let mut files = vec![];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            let path = entry.path();
            let relative = path.strip_prefix(&root).map_err(io::Error::other)?;
            if relative.components().count() > 25 {
                return Err(io::Error::other("Backup directory exceeds the depth limit"));
            }
            if kind.is_dir() {
                pending.push(path);
            } else if kind.is_file() {
                files.push(BackupFile {
                    name: relative.to_string_lossy().into_owned(),
                    bytes: regular_file(&path)?.metadata()?.len(),
                });
                if files.len() == 500 {
                    break;
                }
            } else {
                return Err(io::Error::other("Unexpected entry in backup"));
            }
        }
        if files.len() == 500 {
            break;
        }
    }
    files.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(files)
}

#[cfg(test)]
thread_local! {
    /// Lets tests write into the live save between the pre-restore backup and
    /// the directory exchange, to exercise the preserved-stage recovery path.
    static RESTORE_FAULT: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
}

/// Restores into the folder the backup was taken from.
#[cfg(test)]
pub fn restore(app: &Path, target: &Path, profile: &str, key: &str) -> io::Result<Backup> {
    restore_relocated(app, target, profile, key, &[])
}

/// Restores a backup into `target`. `moves` is the verified relocation
/// history (`from`, `to`) of the installation that owns `target`, oldest
/// first: a backup recorded under an earlier root of that same installation
/// is mapped through it before the paths are compared.
pub fn restore_relocated(
    app: &Path,
    target: &Path,
    profile: &str,
    key: &str,
    moves: &[(PathBuf, PathBuf)],
) -> io::Result<Backup> {
    if !id(key) {
        return Err(io::Error::other("Invalid backup ID"));
    }
    let source = checked_dir(app, &Path::new("backups").join(key))?;
    let metadata = read_backup(&source)?;
    if metadata.profile != profile || metadata.id != key {
        return Err(io::Error::other("Backup belongs to a different profile"));
    }
    if let Some(recorded) = &metadata.root {
        let current = fs::canonicalize(target).unwrap_or_else(|_| target.to_path_buf());
        let mut recorded = PathBuf::from(recorded);
        for (from, to) in moves {
            if let Ok(rest) = recorded.strip_prefix(from) {
                recorded = to.join(rest);
            }
        }
        let original = fs::canonicalize(&recorded).unwrap_or(recorded);
        if current != original {
            return Err(io::Error::other(format!(
                "This backup was made for {}, but the selected save profile is {}. Restore it from the runtime installation it belongs to, or create a new backup of this profile. Nothing was changed.",
                original.display(),
                current.display()
            )));
        }
    }
    let original = fs::symlink_metadata(target)?;
    if !original.is_dir() {
        return Err(io::Error::other("Save profile is not a real directory"));
    }
    let parent = target
        .parent()
        .ok_or_else(|| io::Error::other("Invalid save root"))?;
    let stage = tempfile::Builder::new()
        .prefix(".vi-restore-")
        .tempdir_in(parent)?;
    let replacement = stage.path().join("data");
    fs::create_dir(&replacement)?;
    let mut copied = Inventory::default();
    walk(&source.join("data"), Some(&replacement), &mut copied, 0)?;
    if copied.files != metadata.inventory.files || copied.bytes != metadata.inventory.bytes {
        return Err(io::Error::other(
            "Backup contents differ from its inventory",
        ));
    }
    let expected = metadata.digest.as_ref().ok_or_else(|| {
        io::Error::other(
            "This backup has no integrity digest, so it cannot be verified before replacing the live save. Create a new backup from the current profile. Nothing was changed.",
        )
    })?;
    if tree_digest(&replacement)? != *expected {
        return Err(io::Error::other(
            "Backup checksum mismatch. The current profile was preserved.",
        ));
    }
    File::open(&replacement)?.sync_all()?;
    let parent_fd = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(parent)?;
    let stage_fd = File::open(stage.path())?;
    let previous = backup(app, target, profile, "Before restore")?;
    #[cfg(test)]
    if RESTORE_FAULT.with(|fault| fault.get()) == 1 {
        fs::write(target.join("arrived-during-restore"), b"new")?;
    }
    let checked = fs::symlink_metadata(target)?;
    if !checked.is_dir() || checked.dev() != original.dev() || checked.ino() != original.ino() {
        return Err(io::Error::other(
            "Live save directory changed during restore",
        ));
    }
    let to_cstr = |path: &Path| CString::new(path.as_os_str().as_bytes()).map_err(io::Error::other);
    let from = to_cstr(Path::new("data"))?;
    let to = to_cstr(Path::new(
        target
            .file_name()
            .ok_or_else(|| io::Error::other("Invalid save name"))?,
    ))?;
    if unsafe {
        libc::renameat2(
            stage_fd.as_raw_fd(),
            from.as_ptr(),
            parent_fd.as_raw_fd(),
            to.as_ptr(),
            libc::RENAME_EXCHANGE,
        )
    } != 0
    {
        return Err(io::Error::last_os_error());
    }
    let parent_sync = parent_fd.sync_all();
    let stage_sync = stage_fd.sync_all();
    parent_sync.and(stage_sync).map_err(|error| {
        io::Error::other(format!(
            "The save profile was exchanged, but disk synchronization failed: {error}. The pre-restore backup is {}.",
            previous.id
        ))
    })?;
    // The stage now holds the exact previous live tree. If it differs from the
    // pre-restore backup, the game wrote to the profile between the backup and
    // the exchange. Keep that tree instead of letting the temporary directory
    // delete it, and tell the user where it is.
    if let Some(expected) = &previous.digest {
        let unchanged = tree_digest(&replacement).is_ok_and(|actual| &actual == expected);
        if !unchanged {
            let kept = stage.keep();
            return Err(io::Error::other(format!(
                "The save profile changed while the restore was being prepared. The selected backup was applied, but the exact previous live save is preserved at {}. The automatic pre-restore backup is {}. Nothing was deleted; copy anything you need from the preserved folder, then remove it.",
                kept.display(),
                previous.id
            )));
        }
    }
    Ok(previous)
}

/// Makes every backup older, as if some time went by. Backups of the same
/// second have no order.
#[cfg(test)]
pub fn age_backups(app: &Path) {
    for mut backup in backups(app) {
        backup.created -= 60;
        let base = app.join("backups").join(&backup.id);
        write_json(&base.join("metadata.json"), &backup).unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn coordination_lock_is_close_on_exec() {
        let dir = tempfile::tempdir().unwrap();
        let lease = lock(&dir.path().join("vi-runtime.lock")).unwrap();
        let flags = unsafe { libc::fcntl(lease.0.as_raw_fd(), libc::F_GETFD) };
        assert!(flags >= 0 && flags & libc::FD_CLOEXEC != 0);
    }

    #[test]
    fn unchanged_pre_session_snapshot_is_reused_and_corruption_triggers_recovery() {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("app");
        let saves = root.path().join("saves");
        fs::create_dir(&saves).unwrap();
        fs::write(saves.join("slot"), "before").unwrap();
        ensure_session_backup(&data, &saves, "fixture", BEFORE_SESSION).unwrap();
        ensure_session_backup(&data, &saves, "fixture", BEFORE_SESSION).unwrap();
        let snapshots = backups(&data);
        assert_eq!(snapshots.len(), 1);
        fs::write(
            data.join("backups")
                .join(&snapshots[0].id)
                .join("data/slot"),
            "change",
        )
        .unwrap();
        ensure_session_backup(&data, &saves, "fixture", BEFORE_SESSION).unwrap();
        assert_eq!(backups(&data).len(), 2);
    }

    #[test]
    fn backup_and_restore_keep_previous_and_reject_cross_profile() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("app");
        let saves = dir.path().join("saves");
        fs::create_dir(&saves).unwrap();
        fs::write(saves.join("slot"), b"original").unwrap();
        let first = backup(&app, &saves, "primary", "Manual").unwrap();
        fs::write(saves.join("slot"), b"current").unwrap();
        assert!(restore(&app, &saves, "experimental", &first.id).is_err());
        let previous = restore(&app, &saves, "primary", &first.id).unwrap();
        assert_eq!(fs::read(saves.join("slot")).unwrap(), b"original");
        assert_eq!(
            fs::read(app.join("backups").join(previous.id).join("data/slot")).unwrap(),
            b"current"
        );
        assert_eq!(backups(&app).len(), 2);
        let files = inspect_backup(&app, &first.id).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].name, "slot");
        assert_eq!(files[0].bytes, 8);
    }

    #[test]
    fn same_length_corruption_never_replaces_live_saves() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("app");
        let saves = dir.path().join("saves");
        fs::create_dir(&saves).unwrap();
        fs::write(saves.join("slot"), b"good").unwrap();
        let snapshot = backup(&app, &saves, "primary", "Manual").unwrap();
        fs::write(
            app.join("backups").join(&snapshot.id).join("data/slot"),
            b"evil",
        )
        .unwrap();
        fs::write(saves.join("slot"), b"live").unwrap();
        assert!(
            restore(&app, &saves, "primary", &snapshot.id)
                .unwrap_err()
                .to_string()
                .contains("checksum")
        );
        assert_eq!(fs::read(saves.join("slot")).unwrap(), b"live");
    }

    #[test]
    fn writes_during_a_restore_are_preserved_instead_of_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("app");
        let parent = dir.path().join("Games/runtime");
        let saves = parent.join("saves");
        fs::create_dir_all(&saves).unwrap();
        fs::write(saves.join("slot"), b"backup").unwrap();
        let snapshot = backup(&app, &saves, "primary", "Manual").unwrap();
        fs::write(saves.join("slot"), b"live").unwrap();
        RESTORE_FAULT.with(|fault| fault.set(1));
        let outcome = restore(&app, &saves, "primary", &snapshot.id);
        RESTORE_FAULT.with(|fault| fault.set(0));
        let error = outcome.unwrap_err().to_string();
        assert!(error.contains("preserved at"), "{error}");
        // The selected backup was applied...
        assert_eq!(fs::read(saves.join("slot")).unwrap(), b"backup");
        // ...and the newest live write survives in the kept staging tree.
        let stages: Vec<_> = fs::read_dir(&parent)
            .unwrap()
            .flatten()
            .filter(|entry| {
                entry
                    .file_name()
                    .to_str()
                    .is_some_and(|name| name.starts_with(".vi-restore-"))
            })
            .collect();
        assert_eq!(stages.len(), 1, "{stages:?}");
        let kept = stages[0].path().join("data");
        assert_eq!(fs::read(kept.join("slot")).unwrap(), b"live");
        assert_eq!(
            fs::read(kept.join("arrived-during-restore")).unwrap(),
            b"new"
        );
    }

    #[test]
    fn a_backup_without_a_digest_is_refused_instead_of_replacing_live_saves() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("app");
        let saves = dir.path().join("saves");
        fs::create_dir(&saves).unwrap();
        fs::write(saves.join("slot"), b"good").unwrap();
        let snapshot = backup(&app, &saves, "primary", "Manual").unwrap();
        let metadata_path = app.join("backups").join(&snapshot.id).join("metadata.json");
        let mut metadata: serde_json::Value = json(&metadata_path).unwrap();
        metadata.as_object_mut().unwrap().remove("digest");
        fs::write(&metadata_path, serde_json::to_vec(&metadata).unwrap()).unwrap();
        // Same-length corruption would pass an inventory-only check.
        fs::write(
            app.join("backups").join(&snapshot.id).join("data/slot"),
            b"evil",
        )
        .unwrap();
        fs::write(saves.join("slot"), b"live").unwrap();
        let error = restore(&app, &saves, "primary", &snapshot.id).unwrap_err();
        assert!(error.to_string().contains("no integrity digest"), "{error}");
        assert_eq!(fs::read(saves.join("slot")).unwrap(), b"live");
    }

    #[test]
    fn pruning_keeps_newest_automatic_snapshots_and_every_manual_backup() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("app");
        let saves = dir.path().join("saves");
        fs::create_dir(&saves).unwrap();
        let manual = backup(&app, &saves, "primary", "Manual backup").unwrap();
        let other = backup(&app, &saves, "other", BEFORE_SESSION).unwrap();
        for index in 0..4 {
            fs::write(saves.join("slot"), index.to_string()).unwrap();
            backup(&app, &saves, "primary", BEFORE_SESSION).unwrap();
        }
        // Same-second snapshots sort by ID, so derive the expected order from the listing.
        let order: Vec<_> = backups(&app)
            .into_iter()
            .filter(|b| b.profile == "primary" && b.reason == BEFORE_SESSION)
            .map(|b| b.id)
            .collect();
        assert_eq!(prune_automatic(&app, "primary", 2).unwrap(), 2);
        let left: Vec<_> = backups(&app).into_iter().map(|b| b.id).collect();
        assert!(left.contains(&manual.id) && left.contains(&other.id));
        assert!(left.contains(&order[0]) && left.contains(&order[1]));
        assert!(!left.contains(&order[2]) && !left.contains(&order[3]));
        // A limit of zero still keeps the newest snapshot.
        assert_eq!(prune_automatic(&app, "primary", 0).unwrap(), 1);
    }

    #[test]
    fn a_backup_after_a_session_counts_with_the_one_before_the_next() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("app");
        let saves = dir.path().join("saves");
        fs::create_dir(&saves).unwrap();
        for state in ["one", "two", "three"] {
            age_backups(&app);
            fs::write(saves.join("slot"), state).unwrap();
            ensure_session_backup(&app, &saves, "primary", AFTER_SESSION).unwrap();
            // Nothing changed until the next session.
            ensure_session_backup(&app, &saves, "primary", BEFORE_SESSION).unwrap();
        }
        assert_eq!(backups(&app).len(), 3);
        assert_eq!(prune_automatic(&app, "primary", 1).unwrap(), 2);
        assert_eq!(backups(&app)[0].reason, AFTER_SESSION);
    }

    #[test]
    fn a_named_backup_is_kept_until_its_name_is_taken_away() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("app");
        let saves = dir.path().join("saves");
        fs::create_dir(&saves).unwrap();
        fs::write(saves.join("slot"), "one").unwrap();
        let kept = backup(&app, &saves, "primary", BEFORE_SESSION).unwrap();
        let name = backup_name("  Before the last mission ").unwrap();
        name_backup(&app, &kept.id, name).unwrap();
        age_backups(&app);
        for index in 0..3 {
            fs::write(saves.join("slot"), index.to_string()).unwrap();
            backup(&app, &saves, "primary", BEFORE_SESSION).unwrap();
        }
        assert_eq!(prune_automatic(&app, "primary", 1).unwrap(), 2);
        let named = backups(&app)
            .into_iter()
            .find(|backup| backup.id == kept.id)
            .expect("the named backup is kept");
        assert_eq!(named.name.as_deref(), Some("Before the last mission"));
        // It is still the same backup.
        fs::write(saves.join("slot"), "live").unwrap();
        restore(&app, &saves, "primary", &kept.id).unwrap();
        assert_eq!(fs::read(saves.join("slot")).unwrap(), b"one");

        name_backup(&app, &kept.id, None).unwrap();
        prune_automatic(&app, "primary", 1).unwrap();
        assert!(backups(&app).iter().all(|backup| backup.id != kept.id));

        assert_eq!(backup_name("  ").unwrap(), None);
        assert!(backup_name("two\nlines").is_err());
        assert!(backup_name(&"x".repeat(81)).is_err());
        assert!(name_backup(&app, "../primary", None).is_err());
    }

    #[test]
    fn deleting_a_backup_rejects_links_and_traversal_and_sweeps_trash() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("app");
        let saves = dir.path().join("saves");
        fs::create_dir(&saves).unwrap();
        fs::write(saves.join("slot"), b"keep").unwrap();
        let outside = dir.path().join("outside");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("precious"), b"x").unwrap();
        private_dir(&app.join("backups")).unwrap();
        symlink(&outside, app.join("backups").join("1-link")).unwrap();
        assert!(delete_backup(&app, "1-link").is_err());
        assert!(delete_backup(&app, "../outside").is_err());
        assert!(outside.join("precious").exists());
        let snapshot = backup(&app, &saves, "primary", "Manual backup").unwrap();
        delete_backup(&app, &snapshot.id).unwrap();
        assert!(backups(&app).is_empty());
        assert!(saves.join("slot").exists());
        let leftover = app.join("backups").join(".trash-1-stale");
        fs::create_dir_all(leftover.join("data")).unwrap();
        sweep_trash(&app.join("backups"));
        assert!(!leftover.exists());
        assert!(app.join("backups/1-link").exists());
    }

    #[test]
    fn newer_backup_metadata_is_skipped_and_never_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("app");
        let backup = app.join("backups/100-fixture");
        fs::create_dir_all(backup.join("data/slot")).unwrap();
        fs::write(backup.join("data/slot/save"), b"progress").unwrap();
        let metadata = format!(
            r#"{{"version":{},"id":"100-fixture","profile":"cnf","created":1,"reason":"Before session","inventory":{{"files":1,"bytes":8}},"digest":null}}"#,
            BACKUP_VERSION + 1
        );
        fs::write(backup.join("metadata.json"), &metadata).unwrap();
        let target = dir.path().join("saves");
        fs::create_dir_all(&target).unwrap();
        fs::write(target.join("live"), b"live").unwrap();

        assert!(backups(&app).is_empty());
        assert!(inspect_backup(&app, "100-fixture").is_err());
        assert!(restore(&app, &target, "cnf", "100-fixture").is_err());
        assert_eq!(
            fs::read_to_string(backup.join("metadata.json")).unwrap(),
            metadata
        );
        assert_eq!(
            fs::read(backup.join("data/slot/save")).unwrap(),
            b"progress"
        );
        assert_eq!(fs::read(target.join("live")).unwrap(), b"live");
    }

    #[test]
    #[ignore = "requires a small filesystem; set VI_TEST_DISK_FULL_DIR to a disposable empty directory"]
    fn a_full_disk_never_partially_modifies_the_live_save() {
        use std::io::Write;
        let base = PathBuf::from(
            std::env::var_os("VI_TEST_DISK_FULL_DIR")
                .expect("set VI_TEST_DISK_FULL_DIR to a small disposable filesystem"),
        );
        let app = base.join("app");
        let saves = base.join("saves");
        fs::create_dir(&saves).unwrap();
        fs::write(saves.join("slot"), b"live").unwrap();
        let snapshot = backup(&app, &saves, "primary", "Manual").unwrap();

        // Fill the disposable filesystem until the kernel refuses more data.
        let mut filler = fs::File::create(base.join("filler")).unwrap();
        let chunk = vec![0u8; 64 * 1024];
        loop {
            match filler.write_all(&chunk) {
                Ok(()) => {}
                Err(error) if error.raw_os_error() == Some(libc::ENOSPC) => break,
                Err(error) => panic!("unexpected fill error: {error}"),
            }
        }
        filler.sync_all().unwrap();

        // A new backup cannot complete and leaves the live save untouched.
        let backup_error = backup(&app, &saves, "primary", "Manual").unwrap_err();
        assert!(
            backup_error.raw_os_error() == Some(libc::ENOSPC)
                || backup_error.to_string().contains("No space"),
            "{backup_error}"
        );
        assert_eq!(fs::read(saves.join("slot")).unwrap(), b"live");

        // A restore fails before the exchange; the live save is not replaced.
        let restore_error = restore(&app, &saves, "primary", &snapshot.id).unwrap_err();
        assert!(
            restore_error.raw_os_error() == Some(libc::ENOSPC)
                || restore_error.to_string().contains("No space"),
            "{restore_error}"
        );
        assert_eq!(fs::read(saves.join("slot")).unwrap(), b"live");
    }

    #[test]
    fn a_backup_is_bound_to_the_installation_it_came_from() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("app");
        let first = dir.path().join("first/saves");
        let second = dir.path().join("second/saves");
        fs::create_dir_all(&first).unwrap();
        fs::create_dir_all(&second).unwrap();
        fs::write(first.join("slot"), b"first").unwrap();
        fs::write(second.join("slot"), b"second").unwrap();
        let snapshot = backup(&app, &first, "shared-profile", "Manual").unwrap();
        assert_eq!(
            snapshot.root.as_deref(),
            Some(fs::canonicalize(&first).unwrap().to_str().unwrap())
        );
        // The same profile name in another installation is refused, even
        // though the metadata says the profile matches.
        let error = restore(&app, &second, "shared-profile", &snapshot.id).unwrap_err();
        assert!(error.to_string().contains("was made for"), "{error}");
        assert_eq!(fs::read(second.join("slot")).unwrap(), b"second");
        // The owning installation still restores.
        restore(&app, &first, "shared-profile", &snapshot.id).unwrap();
    }

    #[test]
    fn a_backup_follows_its_installation_through_a_verified_relocation() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("app");
        let (old, new) = (dir.path().join("old"), dir.path().join("new"));
        let other = dir.path().join("other/saves");
        fs::create_dir_all(old.join("saves")).unwrap();
        fs::create_dir_all(&other).unwrap();
        fs::write(old.join("saves/slot"), b"before").unwrap();
        let snapshot = backup(&app, &old.join("saves"), "profile", "Manual").unwrap();
        fs::rename(&old, &new).unwrap();
        fs::write(new.join("saves/slot"), b"after").unwrap();

        // Without the installation's relocation history the path differs.
        assert!(restore(&app, &new.join("saves"), "profile", &snapshot.id).is_err());
        // Another installation's history does not unlock it.
        let unrelated = [(dir.path().join("elsewhere"), new.clone())];
        assert!(
            restore_relocated(
                &app,
                &new.join("saves"),
                "profile",
                &snapshot.id,
                &unrelated
            )
            .is_err()
        );
        // Nor does this history let it restore into a different folder.
        let history = [(old.clone(), new.clone())];
        assert!(restore_relocated(&app, &other, "profile", &snapshot.id, &history).is_err());
        restore_relocated(&app, &new.join("saves"), "profile", &snapshot.id, &history).unwrap();
        assert_eq!(fs::read(new.join("saves/slot")).unwrap(), b"before");
    }

    #[test]
    fn interrupted_backup_and_restore_staging_and_session_temp_are_swept() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("app");
        let data = app.join("data");
        let save_root = dir.path().join("Games/runtime");
        fs::create_dir_all(app.join("backups/.stage-leftover/data")).unwrap();
        fs::create_dir_all(save_root.join(".vi-restore-leftover/data")).unwrap();
        fs::create_dir_all(&data).unwrap();
        fs::write(data.join("audited-leftover"), b"wrapper").unwrap();
        fs::write(data.join("session-leftover"), b"name").unwrap();
        fs::write(data.join("keep.txt"), b"keep").unwrap();
        fs::create_dir_all(data.join("audited-directory")).unwrap();
        let outside = dir.path().join("outside");
        fs::create_dir_all(&outside).unwrap();
        symlink(&outside, data.join("session-link")).unwrap();

        sweep_backup_staging(&app);
        sweep_restore_staging(&save_root);
        sweep_session_temp(&data);

        assert!(!app.join("backups/.stage-leftover").exists());
        assert!(!save_root.join(".vi-restore-leftover").exists());
        assert!(!data.join("audited-leftover").exists());
        assert!(!data.join("session-leftover").exists());
        assert!(data.join("keep.txt").is_file());
        assert!(data.join("audited-directory").is_dir());
        assert!(data.join("session-link").is_symlink());
        assert!(outside.exists());
    }

    #[test]
    fn disk_usage_counts_hard_links_once_and_skips_symlink_targets() {
        let dir = tempfile::tempdir().unwrap();
        let tree = dir.path().join("tree");
        fs::create_dir(&tree).unwrap();
        fs::write(tree.join("a"), vec![1u8; 64 * 1024]).unwrap();
        let single = disk_usage(&tree, &mut Default::default()).bytes;
        fs::hard_link(tree.join("a"), tree.join("b")).unwrap();
        let big = dir.path().join("big");
        fs::write(&big, vec![1u8; 1024 * 1024]).unwrap();
        symlink(&big, tree.join("link")).unwrap();
        let usage = disk_usage(&tree, &mut Default::default());
        assert!(usage.complete);
        assert!(usage.bytes >= 64 * 1024 && usage.bytes < single + 8192);
    }

    #[test]
    fn operation_locks_are_exclusive_and_reusable() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("operations.lock");
        let held = lock(&path).unwrap();
        assert_eq!(lock(&path).unwrap_err().kind(), io::ErrorKind::WouldBlock);
        drop(held);
        assert!(lock(&path).is_ok());
    }

    #[test]
    fn no_symlinks_or_traversal_in_save_operations() {
        let dir = tempfile::tempdir().unwrap();
        symlink("/etc/passwd", dir.path().join("slot")).unwrap();
        assert!(inventory(dir.path()).is_err());
        assert!(!id("../slot"));
        assert!(checked_dir(dir.path(), Path::new("..")).is_err());
    }
}

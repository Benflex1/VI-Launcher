//! Shared staging primitives for runtime lifecycle (C02) and mod deployment
//! (M02/M05).
//!
//! - [`StagingArea::create`] gives every operation its own uniquely named,
//!   private directory. Nothing is ever staged into a shared fixed path, so
//!   two operations cannot destroy each other's work.
//! - A [`StagingDir`] is removed when dropped unless it was committed, so an
//!   error path never leaves partial content behind.
//! - [`StagingArea::sweep`] removes leftovers of crashed processes only: the
//!   owning PID is part of the name and live owners are skipped.
//! - [`ensure_free_space`] refuses work that would fill the filesystem.
//! - [`rename_noreplace`] commits a staged tree without ever replacing an
//!   existing file or directory.

use std::ffi::CString;
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const PREFIX: &str = "op-";
static COUNTER: AtomicU64 = AtomicU64::new(0);

/// A private directory that holds per-operation staging directories.
#[derive(Clone, Debug)]
pub struct StagingArea {
    root: PathBuf,
}

impl StagingArea {
    /// Opens (creating if needed) a private staging root. The root must be a
    /// real directory, not a link.
    pub fn new(root: &Path) -> io::Result<Self> {
        crate::storage::private_dir(root)?;
        if !fs::symlink_metadata(root)?.is_dir() {
            return Err(io::Error::other("The staging root is not a directory"));
        }
        Ok(Self {
            root: root.to_path_buf(),
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Creates a new, empty, private staging directory. `label` is a short
    /// ASCII tag that only helps diagnostics.
    pub fn create(&self, label: &str) -> io::Result<StagingDir> {
        if !crate::storage::id(label) {
            return Err(io::Error::other("Invalid staging label"));
        }
        let pid = std::process::id();
        for _ in 0..64 {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos());
            let count = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = self
                .root
                .join(format!("{PREFIX}{pid}-{nanos:x}-{count}-{label}"));
            match fs::create_dir(&path) {
                Ok(()) => {
                    use std::os::unix::fs::PermissionsExt;
                    fs::set_permissions(&path, fs::Permissions::from_mode(0o700))?;
                    return Ok(StagingDir {
                        path,
                        committed: false,
                    });
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }
        }
        Err(io::Error::other("Could not create a unique staging folder"))
    }

    /// Removes staging directories left by processes that no longer exist.
    /// Directories of live processes (including this one) are kept. Returns
    /// the number removed.
    pub fn sweep(&self) -> usize {
        let Ok(entries) = fs::read_dir(&self.root) else {
            return 0;
        };
        let mut removed = 0;
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(pid) = name
                .to_str()
                .and_then(|name| name.strip_prefix(PREFIX))
                .and_then(|rest| rest.split('-').next())
                .and_then(|pid| pid.parse::<i32>().ok())
            else {
                continue;
            };
            if pid_alive(pid) {
                continue;
            }
            if entry.file_type().is_ok_and(|kind| kind.is_dir())
                && remove_tree(&entry.path()).is_ok()
            {
                removed += 1;
            }
        }
        removed
    }
}

pub(crate) fn pid_alive(pid: i32) -> bool {
    if pid <= 0 {
        return false;
    }
    // SAFETY: signal 0 only checks for existence and permission.
    let result = unsafe { libc::kill(pid, 0) };
    result == 0 || io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

/// An operation's staging directory. Removed on drop unless committed.
#[derive(Debug)]
pub struct StagingDir {
    path: PathBuf,
    committed: bool,
}

impl StagingDir {
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Moves the staged tree (or `relative` inside it) to `target` with
    /// [`rename_noreplace`]. On success the staging directory is consumed.
    pub fn commit(mut self, relative: Option<&str>, target: &Path) -> io::Result<()> {
        let source = match relative {
            Some(relative) => {
                crate::archive::resolve_below(&self.path, relative).map_err(io::Error::other)?
            }
            None => self.path.clone(),
        };
        move_noreplace(&source, target)?;
        if let Some(parent) = target.parent() {
            fsync_dir(parent)?;
        }
        if relative.is_none() {
            self.committed = true;
        }
        Ok(())
    }
}

impl Drop for StagingDir {
    fn drop(&mut self) {
        if !self.committed {
            let _ = remove_tree(&self.path);
        }
    }
}

#[cfg(test)]
thread_local! {
    /// Test-only override of the free space reported for every path.
    pub(crate) static FREE_SPACE_OVERRIDE: std::cell::Cell<Option<u64>> =
        const { std::cell::Cell::new(None) };
}

/// Bytes available to an unprivileged user on the filesystem holding `path`.
pub fn free_space(path: &Path) -> io::Result<u64> {
    #[cfg(test)]
    if let Some(bytes) = FREE_SPACE_OVERRIDE.with(std::cell::Cell::get) {
        return Ok(bytes);
    }
    let c_path = CString::new(path.as_os_str().as_bytes()).map_err(io::Error::other)?;
    let mut stat = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: valid NUL-terminated path and a writable statvfs buffer.
    if unsafe { libc::statvfs(c_path.as_ptr(), stat.as_mut_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: statvfs succeeded and initialised the buffer.
    let stat = unsafe { stat.assume_init() };
    #[allow(
        clippy::unnecessary_cast,
        reason = "field widths differ between targets"
    )]
    let available = (stat.f_bavail as u64).saturating_mul(stat.f_frsize as u64);
    Ok(available)
}

/// Refuses an operation that needs `required` bytes on `path`'s filesystem
/// unless at least that much plus a fixed reserve (256 MiB) stays free.
pub fn ensure_free_space(path: &Path, required: u64) -> Result<(), String> {
    const RESERVE: u64 = 256 * 1024 * 1024;
    let available = free_space(path).map_err(|e| format!("Cannot check free space: {e}"))?;
    if available < required.saturating_add(RESERVE) {
        return Err(format!(
            "Not enough disk space: {} MiB needed (including a 256 MiB reserve), {} MiB free",
            required.saturating_add(RESERVE) / 1024 / 1024,
            available / 1024 / 1024
        ));
    }
    Ok(())
}

/// Renames without ever replacing an existing target, using
/// `renameat2(RENAME_NOREPLACE)`. A plain `rename` silently replaces an empty
/// directory or a file.
pub fn rename_noreplace(from: &Path, to: &Path) -> io::Result<()> {
    let from = CString::new(from.as_os_str().as_bytes()).map_err(io::Error::other)?;
    let to_c = CString::new(to.as_os_str().as_bytes()).map_err(io::Error::other)?;
    // SAFETY: valid NUL-terminated paths.
    if unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            from.as_ptr(),
            libc::AT_FDCWD,
            to_c.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    } == 0
    {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    match error.raw_os_error() {
        Some(libc::EEXIST) => Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("{} already exists; nothing was replaced", to.display()),
        )),
        Some(libc::EINVAL) | Some(libc::ENOSYS) => Err(io::Error::other(
            "This filesystem cannot rename without replacing; nothing was changed",
        )),
        _ => Err(error),
    }
}

/// Like [`rename_noreplace`], but also moves a sealed (read-only) directory.
/// Linux needs write permission on a directory to move it to another parent
/// (its `..` entry changes), so the owner write bit is added for the move and
/// the original mode is restored afterwards, on success and on failure.
pub fn move_noreplace(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let metadata = fs::symlink_metadata(from)?;
    let mode = metadata.permissions().mode();
    let sealed = metadata.is_dir() && mode & 0o200 == 0;
    if sealed {
        fs::set_permissions(from, fs::Permissions::from_mode(mode | 0o200))?;
    }
    let result = rename_noreplace(from, to);
    if sealed {
        let now = if result.is_ok() { to } else { from };
        fs::set_permissions(now, fs::Permissions::from_mode(mode))?;
    }
    result
}

/// Removes a tree, first restoring owner write/execute on its directories so
/// sealed (0500/0400) content can be deleted. Never follows links.
pub fn remove_tree(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fn unseal(path: &Path) -> io::Result<()> {
        let metadata = fs::symlink_metadata(path)?;
        if !metadata.is_dir() {
            return Ok(());
        }
        let mode = metadata.permissions().mode();
        if mode & 0o700 != 0o700 {
            fs::set_permissions(path, fs::Permissions::from_mode(mode | 0o700))?;
        }
        for entry in fs::read_dir(path)? {
            unseal(&entry?.path())?;
        }
        Ok(())
    }
    match unseal(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        result => result?,
    }
    fs::remove_dir_all(path)
}

/// Flushes a directory's entries to disk.
pub fn fsync_dir(path: &Path) -> io::Result<()> {
    fs::File::open(path)?.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn staging_directories_are_unique_private_and_removed_on_drop() {
        let temp = tempfile::tempdir().unwrap();
        let area = StagingArea::new(&temp.path().join("stage")).unwrap();
        let a = area.create("install").unwrap();
        let b = area.create("install").unwrap();
        assert_ne!(a.path(), b.path());
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(a.path()).unwrap().permissions().mode() & 0o777,
            0o700
        );
        fs::write(a.path().join("partial"), b"x").unwrap();
        let path = a.path().to_path_buf();
        drop(a);
        assert!(!path.exists());
        assert!(b.path().exists());
        assert!(area.create("../escape").is_err());
    }

    #[test]
    fn commit_moves_without_replacing() {
        let temp = tempfile::tempdir().unwrap();
        let area = StagingArea::new(&temp.path().join("stage")).unwrap();
        let stage = area.create("install").unwrap();
        fs::write(stage.path().join("f"), b"new").unwrap();
        let target = temp.path().join("version");
        fs::create_dir(&target).unwrap();
        let error = stage.commit(None, &target).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert!(
            fs::read_dir(&target).unwrap().next().is_none(),
            "existing target untouched"
        );
        // The failed commit dropped the stage; a fresh one succeeds.
        let stage = area.create("install").unwrap();
        fs::create_dir(stage.path().join("content")).unwrap();
        fs::write(stage.path().join("content/f"), b"new").unwrap();
        let fresh = temp.path().join("fresh");
        stage.commit(Some("content"), &fresh).unwrap();
        assert_eq!(fs::read(fresh.join("f")).unwrap(), b"new");
        assert_eq!(
            fs::read_dir(area.root()).unwrap().count(),
            0,
            "stage removed after partial commit"
        );
    }

    #[test]
    fn sweep_removes_only_dead_owners() {
        let temp = tempfile::tempdir().unwrap();
        let area = StagingArea::new(&temp.path().join("stage")).unwrap();
        let live = area.create("live").unwrap();
        // PID 0x7ffffffe is far above pid_max and therefore never alive.
        fs::create_dir(area.root().join("op-2147483646-1-0-dead")).unwrap();
        fs::create_dir(area.root().join("unrelated")).unwrap();
        assert_eq!(area.sweep(), 1);
        assert!(live.path().exists());
        assert!(area.root().join("unrelated").exists());
    }

    #[test]
    fn sealed_trees_can_be_moved_and_removed() {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::tempdir().unwrap();
        let area = StagingArea::new(&temp.path().join("stage")).unwrap();
        let stage = area.create("generation").unwrap();
        let tree = stage.path().join("gen");
        fs::create_dir_all(tree.join("sub")).unwrap();
        fs::write(tree.join("sub/plugin.asi"), b"x").unwrap();
        let seal = |path: &Path, mode| {
            fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap()
        };
        seal(&tree.join("sub/plugin.asi"), 0o400);
        seal(&tree.join("sub"), 0o500);
        seal(&tree, 0o500);
        let deploy = temp.path().join("deploy");
        fs::create_dir(&deploy).unwrap();
        move_noreplace(&tree, &deploy.join("gen-1")).unwrap();
        assert_eq!(
            fs::metadata(deploy.join("gen-1"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o500
        );
        // A sealed tree left in a stage is still removed on drop.
        fs::create_dir(stage.path().join("left")).unwrap();
        seal(&stage.path().join("left"), 0o500);
        let stage_path = stage.path().to_path_buf();
        drop(stage);
        assert!(!stage_path.exists());
        remove_tree(&deploy.join("gen-1")).unwrap();
        assert!(!deploy.join("gen-1").exists());
        assert!(remove_tree(&deploy.join("missing")).is_ok());
    }

    #[test]
    fn free_space_is_checked_with_a_reserve() {
        let temp = tempfile::tempdir().unwrap();
        assert!(free_space(temp.path()).unwrap() > 0);
        FREE_SPACE_OVERRIDE.with(|value| value.set(Some(300 * 1024 * 1024)));
        assert!(ensure_free_space(temp.path(), 10 * 1024 * 1024).is_ok());
        let error = ensure_free_space(temp.path(), 100 * 1024 * 1024).unwrap_err();
        FREE_SPACE_OVERRIDE.with(|value| value.set(None));
        assert!(error.contains("Not enough disk space"), "{error}");
    }
}

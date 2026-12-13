use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::{io, path::Path, path::PathBuf};

pub const LOCK_NAME: &str = "vi-runtime.lock";

/// Locks held for one coordination lease: the session runtime directory,
/// which terminal workflows and every earlier release lock, and a directory
/// in the user's private launcher data, so two launchers contend even when
/// their environments resolve different session directories.
pub struct Lease {
    _locks: Vec<crate::storage::Lock>,
}

const UNSAFE: &str =
    "Coordination directory is unsafe: expected an owned directory not writable by others";

fn uid() -> u32 {
    unsafe { libc::geteuid() }
}

/// Validates a coordination directory instead of trusting whatever exists at a
/// predictable path. It must be a real directory owned by this user and must not
/// be writable by another user or group, otherwise a lock file could be
/// replaced or redirected.
fn ensure_directory(directory: &Path) -> io::Result<()> {
    match std::fs::symlink_metadata(directory) {
        Ok(metadata) => {
            if !metadata.is_dir()
                || metadata.uid() != uid()
                || metadata.permissions().mode() & 0o022 != 0
            {
                return Err(io::Error::other(UNSAFE));
            }
            Ok(())
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            crate::storage::private_dir(directory)
        }
        Err(error) => Err(error),
    }
}

fn acquire_directories(directories: &[PathBuf]) -> io::Result<Lease> {
    let mut resolved = Vec::with_capacity(directories.len());
    for directory in directories {
        ensure_directory(directory)?;
        resolved.push(std::fs::canonicalize(directory).unwrap_or_else(|_| directory.to_path_buf()));
    }
    // Deterministic order and no duplicate lock on the same inode.
    resolved.sort();
    resolved.dedup();
    let mut locks = Vec::with_capacity(resolved.len());
    for directory in resolved {
        locks.push(crate::storage::lock(&directory.join(LOCK_NAME))?);
    }
    Ok(Lease { _locks: locks })
}

/// User-private coordination directory below the launcher's own data
/// directory. Nobody else can create it, so it cannot be pre-empted.
fn private_root() -> Option<PathBuf> {
    let home = crate::platform::home_dir()?;
    Some(
        crate::platform::data_home(&home)
            .join(crate::platform::APP_DIR)
            .join("coordination"),
    )
}

/// Acquires the session lock and the lock in the user's private data
/// directory. An unsafe directory and contention fail closed.
pub fn acquire(runtime: &Path) -> io::Result<Lease> {
    acquire_with(runtime, private_root().as_deref())
}

/// `private: None` is used by synthetic sessions and isolated tests that must
/// not touch the invoking user's real coordination namespace.
pub(crate) fn acquire_with(runtime: &Path, private: Option<&Path>) -> io::Result<Lease> {
    let mut directories = vec![runtime.to_path_buf()];
    if let Some(private) = private {
        directories.push(private.to_path_buf());
    }
    acquire_directories(&directories)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::MetadataExt, process::Command, thread, time::Duration};

    fn acquire_local(directory: &Path) -> io::Result<Lease> {
        acquire_with(directory, Some(&directory.join("stable")))
    }

    #[test]
    fn a_missing_runtime_directory_is_created_privately() {
        let root = tempfile::tempdir().unwrap();
        let runtime = root.path().join("no-logind/session");
        let lease = acquire_local(&runtime).unwrap();
        assert!(runtime.is_dir());
        assert!(runtime.join(LOCK_NAME).is_file());
        let mode = fs::metadata(&runtime).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700);
        drop(lease);
        assert!(acquire_local(&runtime).is_ok());
    }

    #[test]
    fn unsafe_runtime_directories_are_rejected() {
        let root = tempfile::tempdir().unwrap();

        let real = root.path().join("real");
        fs::create_dir(&real).unwrap();
        let link = root.path().join("link");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        assert!(acquire_local(&link).is_err());

        let writable = root.path().join("writable");
        fs::create_dir(&writable).unwrap();
        fs::set_permissions(&writable, fs::Permissions::from_mode(0o777)).unwrap();
        assert!(acquire_local(&writable).is_err());
    }

    #[test]
    fn the_private_lock_prevents_two_runtime_directories_from_running_together() {
        let root = tempfile::tempdir().unwrap();
        let stable = root.path().join("stable");
        let first = root.path().join("first");
        let second = root.path().join("second");
        let lease = acquire_with(&first, Some(&stable)).unwrap();
        // `second` has its own session directory, but the private lock is shared.
        assert_eq!(
            acquire_with(&second, Some(&stable)).err().unwrap().kind(),
            io::ErrorKind::WouldBlock
        );
        drop(lease);
        assert!(acquire_with(&second, Some(&stable)).is_ok());
    }

    #[test]
    fn terminal_lock_and_launcher_lock_contend_on_the_same_inode() {
        let dir = tempfile::tempdir().unwrap();
        let lease = acquire_local(dir.path()).unwrap();
        let status = Command::new("flock")
            .arg("-n")
            .arg(dir.path().join(LOCK_NAME))
            .arg("true")
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(1));
        drop(lease);
        assert!(acquire_local(dir.path()).is_ok());
    }

    #[test]
    fn a_terminal_lease_blocks_the_launcher() {
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("ready");
        let mut holder = Command::new("flock")
            .arg("-n")
            .arg(dir.path().join(LOCK_NAME))
            .args(["bash", "-c", "touch \"$1\"; sleep 1", "fixture"])
            .arg(&marker)
            .spawn()
            .unwrap();
        for _ in 0..50 {
            if marker.exists() {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        assert!(marker.exists());
        assert_eq!(
            acquire_local(dir.path()).err().unwrap().kind(),
            io::ErrorKind::WouldBlock
        );
        assert!(holder.wait().unwrap().success());
        assert!(acquire_local(dir.path()).is_ok());
    }

    #[test]
    fn a_crashed_owner_leaves_a_reusable_lock_file() {
        let dir = tempfile::tempdir().unwrap();
        let lock = dir.path().join(LOCK_NAME);
        let marker = dir.path().join("held");
        let mut holder = Command::new("flock")
            .args(["-F", "-n"])
            .arg(&lock)
            .args(["bash", "-c", "touch \"$1\"; sleep 5", "fixture"])
            .arg(&marker)
            .spawn()
            .unwrap();
        for _ in 0..200 {
            if marker.exists() {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        assert!(marker.exists(), "the lock holder did not start");
        let contended = (0..100).any(|_| {
            if acquire_local(dir.path())
                .is_err_and(|error| error.kind() == io::ErrorKind::WouldBlock)
            {
                return true;
            }
            thread::sleep(Duration::from_millis(10));
            false
        });
        let before = fs::metadata(&lock).unwrap().ino();
        holder.kill().unwrap();
        holder.wait().unwrap();
        assert!(contended);
        let _lease = acquire_local(dir.path()).unwrap();
        assert_eq!(before, fs::metadata(&lock).unwrap().ino());
    }
}

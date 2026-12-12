use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::{io, path::Path, path::PathBuf};

pub const LOCK_NAME: &str = "vi-runtime.lock";

/// Locks held for one coordination lease.
///
/// A new launcher takes every legacy lock location it can resolve: the current
/// session runtime directory, `/run/user/<uid>` when it exists, and the stable
/// private fallback. Older releases lock exactly one of these paths, so they
/// contend with a new launcher instead of bypassing it. New launchers also
/// contend with each other even if their environments resolve different session
/// directories.
pub struct Lease {
    _locks: Vec<crate::storage::Lock>,
}

const UNSAFE: &str =
    "Coordination directory is unsafe: expected an owned directory not writable by others";

fn uid() -> u32 {
    unsafe { libc::geteuid() }
}

fn stable_root() -> PathBuf {
    std::env::temp_dir().join(format!("vi-launcher-{}", uid()))
}

fn logind_root() -> PathBuf {
    PathBuf::from(format!("/run/user/{}", uid()))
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

/// A candidate lock directory and whether an unsafe one may be skipped.
struct Candidate {
    directory: PathBuf,
    /// Directories below the shared temporary directory are predictable, so
    /// another local user can pre-create them. Skipping such a directory keeps
    /// the launcher usable; the user-private fallback still provides the lock.
    skippable: bool,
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

fn is_unsafe(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::Other && error.to_string() == UNSAFE
}

fn warn_skipped(directory: &Path) {
    static WARNED: std::sync::Once = std::sync::Once::new();
    WARNED.call_once(|| {
        eprintln!(
            "VI Launcher ignored the coordination directory {} because it is not a private \
             directory owned by you. A per-user fallback lock is used instead. Remove it with \
             `rmdir` (or ask your administrator) if it was created by someone else.",
            directory.display()
        );
    });
}

fn acquire_candidates(candidates: Vec<Candidate>, private: Option<PathBuf>) -> io::Result<Lease> {
    let mut directories = Vec::with_capacity(candidates.len() + 1);
    for candidate in candidates {
        match ensure_directory(&candidate.directory) {
            Ok(()) => directories.push(candidate.directory),
            Err(error) if candidate.skippable && is_unsafe(&error) => {
                warn_skipped(&candidate.directory);
            }
            Err(error) => return Err(error),
        }
    }
    if let Some(private) = private {
        directories.push(private);
    }
    if directories.is_empty() {
        return Err(io::Error::other(
            "No usable coordination directory: the session directory is unavailable",
        ));
    }
    acquire_directories(&directories)
}

/// Acquires the session lock, the conventional logind lock when present, the
/// stable per-user fallback and a lock in the user's private data directory.
///
/// The predictable directory under the temporary directory is skipped when
/// another user pre-created it, instead of blocking every launch. The session
/// directory (which falls back to the user's private data directory when
/// logind is absent) and the logind directory that are unsafe still fail
/// closed, as does contention.
pub fn acquire(runtime: &Path) -> io::Result<Lease> {
    let mut candidates = vec![
        // The session directory is also used for sockets and runtime locks, so
        // an unsafe one is never ignored.
        Candidate {
            skippable: false,
            directory: runtime.to_path_buf(),
        },
        Candidate {
            directory: stable_root(),
            skippable: true,
        },
    ];
    let logind = logind_root();
    if logind.is_dir() {
        candidates.push(Candidate {
            directory: logind,
            skippable: false,
        });
    }
    acquire_candidates(candidates, private_root())
}

/// `stable: None` is used by synthetic sessions and isolated tests that must not
/// touch the invoking user's real coordination namespace.
pub(crate) fn acquire_with(runtime: &Path, stable: Option<&Path>) -> io::Result<Lease> {
    let mut directories = vec![runtime.to_path_buf()];
    if let Some(stable) = stable {
        directories.push(stable.to_path_buf());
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

    fn hostile(directory: &Path) {
        fs::create_dir_all(directory).unwrap();
        // Group/world writable stands in for a directory another user created.
        fs::set_permissions(directory, fs::Permissions::from_mode(0o777)).unwrap();
    }

    #[test]
    fn a_pre_created_stable_directory_does_not_block_the_launcher() {
        let root = tempfile::tempdir().unwrap();
        let stable = root.path().join("stable");
        let private = root.path().join("private");
        hostile(&stable);
        let candidates = vec![
            Candidate {
                directory: root.path().join("session"),
                skippable: false,
            },
            Candidate {
                directory: stable.clone(),
                skippable: true,
            },
        ];
        let lease = acquire_candidates(candidates, Some(private.clone())).unwrap();
        // The hostile directory was left alone and holds no lock file.
        assert!(!stable.join(LOCK_NAME).exists());
        // Contention still works through the remaining directories.
        let contender = vec![Candidate {
            directory: root.path().join("other-session"),
            skippable: false,
        }];
        assert_eq!(
            acquire_candidates(contender, Some(private.clone()))
                .err()
                .unwrap()
                .kind(),
            io::ErrorKind::WouldBlock
        );
        drop(lease);
    }

    #[test]
    fn an_unsafe_required_directory_still_fails_closed() {
        let root = tempfile::tempdir().unwrap();
        let session = root.path().join("session");
        hostile(&session);
        let candidates = vec![Candidate {
            directory: session,
            skippable: false,
        }];
        assert!(acquire_candidates(candidates, Some(root.path().join("private"))).is_err());
    }

    #[test]
    fn a_symlinked_stable_directory_is_skipped_not_followed() {
        let root = tempfile::tempdir().unwrap();
        let target = root.path().join("target");
        fs::create_dir(&target).unwrap();
        let stable = root.path().join("stable");
        std::os::unix::fs::symlink(&target, &stable).unwrap();
        let candidates = vec![Candidate {
            directory: stable,
            skippable: true,
        }];
        let _lease = acquire_candidates(candidates, Some(root.path().join("private"))).unwrap();
        assert!(!target.join(LOCK_NAME).exists());
    }

    #[test]
    fn without_any_usable_directory_the_lease_is_refused() {
        let root = tempfile::tempdir().unwrap();
        let stable = root.path().join("stable");
        hostile(&stable);
        let candidates = vec![Candidate {
            directory: stable,
            skippable: true,
        }];
        assert!(acquire_candidates(candidates, None).is_err());
    }

    #[test]
    fn stable_lock_prevents_two_runtime_directories_from_running_together() {
        let root = tempfile::tempdir().unwrap();
        let stable = root.path().join("stable");
        let first = root.path().join("first");
        let second = root.path().join("second");
        let lease = acquire_with(&first, Some(&stable)).unwrap();
        // `second` has its own primary directory, but the stable lock is shared.
        assert_eq!(
            acquire_with(&second, Some(&stable)).err().unwrap().kind(),
            io::ErrorKind::WouldBlock
        );
        drop(lease);
        assert!(acquire_with(&second, Some(&stable)).is_ok());
    }

    #[test]
    fn different_runtime_and_temp_directories_still_contend_through_the_private_root() {
        let root = tempfile::tempdir().unwrap();
        let private = root.path().join("private");
        let first = vec![
            Candidate {
                directory: root.path().join("xdg-a"),
                skippable: false,
            },
            Candidate {
                directory: root.path().join("tmp-a"),
                skippable: true,
            },
        ];
        let other = || {
            vec![
                Candidate {
                    directory: root.path().join("xdg-b"),
                    skippable: false,
                },
                Candidate {
                    directory: root.path().join("tmp-b"),
                    skippable: true,
                },
            ]
        };
        let lease = acquire_candidates(first, Some(private.clone())).unwrap();
        assert_eq!(
            acquire_candidates(other(), Some(private.clone()))
                .err()
                .unwrap()
                .kind(),
            io::ErrorKind::WouldBlock
        );
        drop(lease);
        assert!(acquire_candidates(other(), Some(private)).is_ok());
    }

    #[test]
    fn every_legacy_directory_contends_with_the_combined_lease() {
        let root = tempfile::tempdir().unwrap();
        let directories = [
            root.path().join("xdg"),
            root.path().join("logind"),
            root.path().join("stable"),
        ];
        let lease = acquire_directories(&directories).unwrap();
        // A legacy release locks exactly one of these paths. Each must be
        // unavailable while the new launcher holds the combined lease.
        for directory in &directories {
            let Err(error) = crate::storage::lock(&directory.join(LOCK_NAME)) else {
                panic!("legacy path must be locked: {}", directory.display());
            };
            assert_eq!(error.kind(), io::ErrorKind::WouldBlock);
        }
        drop(lease);
        for directory in &directories {
            assert!(crate::storage::lock(&directory.join(LOCK_NAME)).is_ok());
        }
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

use std::{io, path::Path};

pub const LOCK_NAME: &str = "vi-runtime.lock";

pub fn acquire(runtime: &Path) -> io::Result<crate::storage::Lock> {
    // A session without a prepared XDG runtime directory uses the private
    // fallback from `platform::runtime_dir`; create it on first use without
    // changing the permissions of an existing session directory.
    if std::fs::symlink_metadata(runtime).is_err() {
        crate::storage::private_dir(runtime)?;
    }
    crate::storage::lock(&runtime.join(LOCK_NAME))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::MetadataExt, process::Command, thread, time::Duration};

    #[test]
    fn a_missing_runtime_directory_is_created_privately() {
        let root = tempfile::tempdir().unwrap();
        let runtime = root.path().join("no-logind/session");
        let lease = acquire(&runtime).unwrap();
        assert!(runtime.is_dir());
        assert!(runtime.join(LOCK_NAME).is_file());
        drop(lease);
        assert!(acquire(&runtime).is_ok());
    }

    #[test]
    fn terminal_lock_and_launcher_lock_contend_on_the_same_inode() {
        let dir = tempfile::tempdir().unwrap();
        let lease = acquire(dir.path()).unwrap();
        let status = Command::new("flock")
            .arg("-n")
            .arg(dir.path().join(LOCK_NAME))
            .arg("true")
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(1));
        drop(lease);
        assert!(acquire(dir.path()).is_ok());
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
            acquire(dir.path()).unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
        assert!(holder.wait().unwrap().success());
        assert!(acquire(dir.path()).is_ok());
    }

    #[test]
    fn a_crashed_owner_leaves_a_reusable_lock_file() {
        let dir = tempfile::tempdir().unwrap();
        let lock = dir.path().join(LOCK_NAME);
        let mut holder = Command::new("flock")
            .args(["-F", "-n"])
            .arg(&lock)
            .args(["sleep", "5"])
            .spawn()
            .unwrap();
        let contended = (0..100).any(|_| {
            if acquire(dir.path()).is_err_and(|error| error.kind() == io::ErrorKind::WouldBlock) {
                return true;
            }
            thread::sleep(Duration::from_millis(10));
            false
        });
        let before = fs::metadata(&lock).unwrap().ino();
        holder.kill().unwrap();
        holder.wait().unwrap();
        assert!(contended);
        let _lease = acquire(dir.path()).unwrap();
        assert_eq!(before, fs::metadata(&lock).unwrap().ino());
    }
}

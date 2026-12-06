use std::{io, path::Path};

pub const LOCK_NAME: &str = "vi-runtime.lock";

pub fn acquire(runtime: &Path) -> io::Result<crate::storage::Lock> {
    crate::storage::lock(&runtime.join(LOCK_NAME))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{process::Command, thread, time::Duration};

    #[test]
    fn terminal_lock_and_launcher_lock_contend_on_the_same_inode() {
        let dir = tempfile::tempdir().unwrap();
        let lease = acquire(dir.path()).unwrap();
        let status = Command::new("/usr/bin/flock")
            .arg("-n")
            .arg(dir.path().join(LOCK_NAME))
            .arg("/usr/bin/true")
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
        let mut holder = Command::new("/usr/bin/flock")
            .arg("-n")
            .arg(dir.path().join(LOCK_NAME))
            .args(["/usr/bin/bash", "-c", "touch \"$1\"; sleep 1", "fixture"])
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
}

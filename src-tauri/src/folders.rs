//! Folder checks and creation for the first-run and settings folder pickers.
//!
//! The checks distinguish a missing folder, a file, an unreadable folder and a
//! read-only folder so the user gets one actionable sentence instead of a
//! generic "invalid folder". Nothing here executes or modifies existing files.

use serde::Serialize;
use std::ffi::CString;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path};

/// Result of inspecting a user-supplied folder.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    pub valid: bool,
    pub writable: bool,
    /// True when the folder is missing but can be created with one click.
    pub can_create: bool,
    pub reason: Option<String>,
}

impl Check {
    fn invalid(reason: impl Into<String>) -> Self {
        Self {
            valid: false,
            writable: false,
            can_create: false,
            reason: Some(reason.into()),
        }
    }
}

fn access(path: &Path, mode: libc::c_int) -> bool {
    CString::new(path.as_os_str().as_bytes())
        .is_ok_and(|path| unsafe { libc::access(path.as_ptr(), mode) } == 0)
}

fn nearest_existing(path: &Path) -> Option<&Path> {
    path.ancestors().find(|ancestor| ancestor.exists())
}

pub fn inspect(path: &Path) -> Check {
    if path.as_os_str().is_empty() || !path.is_absolute() {
        return Check::invalid("Enter an absolute path such as /path/to/Games.");
    }
    if path.components().any(|part| part == Component::ParentDir) {
        return Check::invalid(
            "Remove the \"..\" parts from the path and enter the full folder path.",
        );
    }
    match std::fs::metadata(path) {
        Ok(metadata) if metadata.is_dir() => {
            if let Err(error) = std::fs::read_dir(path) {
                return Check::invalid(if error.kind() == io::ErrorKind::PermissionDenied {
                    "VI Launcher is not allowed to read that folder. Choose a folder you own, \
                     or change its permissions in your file manager."
                        .to_owned()
                } else {
                    format!("That folder cannot be read ({error}).")
                });
            }
            Check {
                valid: true,
                writable: access(path, libc::W_OK | libc::X_OK),
                can_create: false,
                reason: None,
            }
        }
        Ok(_) => {
            Check::invalid("That path is a file, not a folder. Choose the folder that contains it.")
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let creatable = nearest_existing(path)
                .is_some_and(|parent| parent.is_dir() && access(parent, libc::W_OK | libc::X_OK));
            Check {
                valid: false,
                writable: false,
                can_create: creatable,
                reason: Some(if creatable {
                    "That folder does not exist yet. Use Create folder, or choose an existing folder."
                        .to_owned()
                } else {
                    "That folder does not exist and VI Launcher cannot create it there. \
                     Choose a folder inside your home directory."
                        .to_owned()
                }),
            }
        }
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => Check::invalid(
            "VI Launcher is not allowed to look inside the parent folder (permission denied). \
             Choose a folder you own.",
        ),
        Err(error) => Check::invalid(format!("That folder cannot be used ({error}).")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn each_problem_gets_its_own_actionable_reason() {
        let root = tempfile::tempdir().unwrap();
        let base = root.path();
        let reason = |path: &Path| inspect(path).reason.unwrap_or_default();
        assert!(reason(Path::new("")).contains("absolute"));
        assert!(reason(Path::new("relative/dir")).contains("absolute"));
        assert!(reason(&base.join("a/../b")).contains(".."));
        let file = base.join("file.txt");
        fs::write(&file, "x").unwrap();
        assert!(reason(&file).contains("file, not a folder"));
        let missing = inspect(&base.join("Games"));
        assert!(!missing.valid && missing.can_create);
        assert!(missing.reason.unwrap().contains("Create folder"));
        let ok = inspect(base);
        assert!(ok.valid && ok.writable && ok.reason.is_none());
    }

    #[test]
    fn read_only_and_unreadable_folders_are_reported_precisely() {
        let root = tempfile::tempdir().unwrap();
        let locked = root.path().join("locked");
        fs::create_dir(&locked).unwrap();
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o500)).unwrap();
        let read_only = inspect(&locked);
        let denied = root.path().join("denied");
        fs::create_dir_all(denied.join("child")).unwrap();
        fs::set_permissions(&denied, fs::Permissions::from_mode(0o000)).unwrap();
        let below = inspect(&denied.join("child"));
        let unreadable = {
            fs::set_permissions(&denied, fs::Permissions::from_mode(0o300)).unwrap();
            inspect(&denied)
        };
        for dir in [&locked, &denied] {
            fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).unwrap();
        }
        // Root bypasses permission bits; assert only where they apply.
        if unsafe { libc::geteuid() } != 0 {
            assert!(read_only.valid && !read_only.writable);
            assert!(
                below
                    .reason
                    .as_deref()
                    .unwrap_or_default()
                    .contains("permission denied"),
                "{below:?}"
            );
            assert!(
                unreadable
                    .reason
                    .as_deref()
                    .unwrap_or_default()
                    .contains("not allowed to read"),
                "{unreadable:?}"
            );
        }
    }
}

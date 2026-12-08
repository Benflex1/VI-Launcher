//! Executable discovery.
//!
//! Tools are found through the user's PATH, platform fallback directories and
//! explicit overrides from `host.json`. No absolute `/usr/bin/...` path is
//! assumed, so NixOS, custom prefixes and Windows layouts work.

use crate::platform;
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Debug, Default)]
pub struct Tools {
    overrides: BTreeMap<String, PathBuf>,
}

impl Tools {
    pub fn new(overrides: BTreeMap<String, PathBuf>) -> Self {
        Self { overrides }
    }

    pub fn find(&self, name: &str) -> Option<PathBuf> {
        let path = self.path_env();
        find_in(name, &path, &self.overrides, &platform::fallback_bin_dirs())
    }

    /// Finds a tool or returns an error that names the tool, the purpose and
    /// the two ways to fix it.
    pub fn require(&self, name: &str, purpose: &str) -> Result<PathBuf, String> {
        self.find(name).ok_or_else(|| {
            format!(
                "{purpose} requires '{name}', which was not found in PATH. \
                 Install it, or set \"tools\": {{\"{name}\": \"/absolute/path\"}} in host.json."
            )
        })
    }

    pub fn command(&self, name: &str, purpose: &str) -> Result<Command, String> {
        Ok(Command::new(self.require(name, purpose)?))
    }

    /// PATH for child processes, falling back to platform conventions.
    pub fn path_env(&self) -> std::ffi::OsString {
        std::env::var_os("PATH").unwrap_or_else(platform::default_path)
    }
}

fn is_executable(path: &Path) -> bool {
    let Ok(metadata) = std::fs::metadata(path) else {
        return false;
    };
    if !metadata.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// Searches overrides, then PATH entries, then fallback directories.
pub fn find_in(
    name: &str,
    path: &OsStr,
    overrides: &BTreeMap<String, PathBuf>,
    fallback: &[PathBuf],
) -> Option<PathBuf> {
    if let Some(value) = overrides.get(name) {
        return is_executable(value).then(|| value.clone());
    }
    let mut dirs: Vec<PathBuf> = std::env::split_paths(path).collect();
    for dir in fallback {
        if !dirs.contains(dir) {
            dirs.push(dir.clone());
        }
    }
    let names = platform::executable_names(name);
    for dir in dirs {
        for candidate in &names {
            let path = dir.join(candidate);
            if is_executable(&path) {
                return Some(path);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[cfg(unix)]
    fn executable(path: &Path) {
        use std::os::unix::fs::PermissionsExt;
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"#!/bin/sh\n").unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn path_overrides_and_fallback_directories_are_searched_in_order() {
        let root = tempfile::tempdir().unwrap();
        let first = root.path().join("first");
        let second = root.path().join("second");
        executable(&first.join("tool"));
        executable(&second.join("tool"));
        let path = std::env::join_paths([&first]).unwrap();
        assert_eq!(
            find_in(
                "tool",
                &path,
                &BTreeMap::new(),
                std::slice::from_ref(&second)
            )
            .unwrap(),
            first.join("tool")
        );
        let override_path = second.join("tool");
        let overrides = BTreeMap::from([("tool".to_owned(), override_path.clone())]);
        assert_eq!(
            find_in("tool", &path, &overrides, &[]).unwrap(),
            override_path
        );
        assert!(find_in("missing", &path, &BTreeMap::new(), &[]).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn non_executable_files_are_rejected_with_an_actionable_error() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("bin");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("tool"), b"not executable").unwrap();
        let path = std::env::join_paths([&dir]).unwrap();
        assert!(find_in("tool", &path, &BTreeMap::new(), &[]).is_none());
        let tools = Tools::default();
        let error = tools
            .require("definitely-not-a-real-tool", "Testing")
            .unwrap_err();
        assert!(error.contains("definitely-not-a-real-tool") && error.contains("host.json"));
    }
}

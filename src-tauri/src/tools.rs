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
    /// The folder with the launcher's own programs ([`crate::needs`]).
    own: Option<PathBuf>,
    /// Stands in for this computer's folders in a test.
    #[cfg(test)]
    system: Option<PathBuf>,
}

impl Tools {
    pub fn new(overrides: BTreeMap<String, PathBuf>) -> Self {
        Self {
            overrides,
            ..Self::default()
        }
    }

    #[cfg(test)]
    pub fn in_system(self, folder: PathBuf) -> Self {
        Self {
            system: Some(folder),
            ..self
        }
    }

    /// Also finds the programs in `folder`, after all others.
    pub fn with_own(self, folder: PathBuf) -> Self {
        Self {
            own: Some(folder),
            ..self
        }
    }

    pub fn find(&self, name: &str) -> Option<PathBuf> {
        let (path, mut fallback) = self.system();
        fallback.extend(self.own.clone());
        find_in(name, &path, &self.overrides, &fallback)
    }

    /// This computer's PATH and the folders to look in after it.
    fn system(&self) -> (std::ffi::OsString, Vec<PathBuf>) {
        #[cfg(test)]
        if let Some(folder) = &self.system {
            return (folder.into(), vec![]);
        }
        (
            std::env::var_os("PATH").unwrap_or_else(platform::default_path),
            platform::fallback_bin_dirs(),
        )
    }

    /// Every folder programs are looked for in, in this order.
    pub fn folders(&self) -> Vec<PathBuf> {
        let (path, fallback) = self.system();
        std::env::split_paths(&path)
            .chain(fallback)
            .chain(self.own.clone())
            .collect()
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
        let (path, _) = self.system();
        let Some(own) = &self.own else {
            return path;
        };
        let folders = std::env::split_paths(&path).chain([own.clone()]);
        std::env::join_paths(folders).unwrap_or(path)
    }
}

pub fn is_executable(path: &Path) -> bool {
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
pub mod tests {
    use super::*;
    use std::fs;

    /// Writes a program that a test starts. A child process writes it: were
    /// it open for writing here, a process that another test starts at that
    /// moment would hold it open too, and starting it would fail with "Text
    /// file busy".
    #[cfg(unix)]
    pub fn program(path: &Path, text: &str) {
        use std::io::Write;
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut child = std::process::Command::new("/bin/sh")
            .args(["-c", "cat >\"$1\" && chmod 755 \"$1\"", "sh"])
            .arg(path)
            .stdin(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        input.write_all(text.as_bytes()).unwrap();
        drop(input);
        assert!(child.wait().unwrap().success());
    }

    #[cfg(unix)]
    fn executable(path: &Path) {
        program(path, "#!/bin/sh\n");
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

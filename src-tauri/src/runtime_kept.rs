//! The version an update replaced (roadmap R01).
//!
//! `previous/` in an install folder holds the package that was there before the
//! present one, with its install record. The saves, the prefix and the caches in
//! `state/` belong to every version and are never moved.
//!
//! While a package is exchanged, the old one waits in `previous.new/` with the
//! files the launcher wrote for it. Renaming that folder to `previous/` is what
//! completes the exchange: as long as `previous.new/` is there, [`repair`] puts
//! the old version back.

use crate::runtime_install::{self, DESCRIPTOR, Installed, RECORD, WRAPPER};
use crate::staging::remove_tree;
use crate::storage;
use std::fs;
use std::path::{Path, PathBuf};

const PREVIOUS: &str = "previous";
const ASIDE: &str = "previous.new";
const PACKAGE: &str = "app";
/// What the launcher writes beside a package, and its name in [`ASIDE`]. Nothing
/// there may look like a runtime of its own.
const WRITTEN: [(&str, &str); 3] = [
    (RECORD, RECORD),
    (WRAPPER, "wrapper"),
    (DESCRIPTOR, "descriptor"),
];

fn there(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

fn clear(path: &Path) -> Result<(), String> {
    if !there(path) {
        return Ok(());
    }
    remove_tree(path).map_err(|error| format!("Could not delete {}: {error}", path.display()))
}

fn rename(from: &Path, to: &Path) -> Result<(), String> {
    fs::rename(from, to).map_err(|error| format!("Could not move {}: {error}", from.display()))
}

/// The version that can be gone back to.
pub fn kept(data: &Path, id: &str) -> Option<Installed> {
    let folder = runtime_install::root(data, id).join(PREVIOUS);
    let record: Installed = storage::json(&folder.join(RECORD)).ok()?;
    // Without its list entry nobody knows how to start it.
    (record.entry.is_some() && folder.join(PACKAGE).is_dir()).then_some(record)
}

/// Deletes the previous version and returns the bytes freed.
pub fn remove(data: &Path, id: &str) -> Result<u64, String> {
    crate::runtime_build::remove_folder(&runtime_install::root(data, id).join(PREVIOUS))
}

/// Exchanges the package in `root`: `put` places the new one at the path it
/// gets, and `write` the files that go with it. The old one becomes the previous
/// version. When anything fails, everything is as it was.
pub fn replace(
    root: &Path,
    put: impl FnOnce(&Path) -> Result<(), String>,
    write: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    repair(root)?;
    let (app, aside) = (root.join(PACKAGE), root.join(ASIDE));
    if !there(&app) {
        put(&app)?;
        return write();
    }
    let result = set_aside(root, &aside)
        .and_then(|()| rename(&app, &aside.join(PACKAGE)))
        .and_then(|()| put(&app))
        .and_then(|()| write());
    if let Err(error) = result {
        return Err(match repair(root) {
            Ok(()) => error,
            Err(worse) => format!("{error} The version before could not be put back: {worse}"),
        });
    }
    // One without a record cannot be started again.
    if !aside.join(RECORD).is_file() {
        return clear(&aside);
    }
    let previous = root.join(PREVIOUS);
    clear(&previous)?;
    rename(&aside, &previous)?;
    for (_, name) in WRITTEN.iter().filter(|(file, _)| *file != RECORD) {
        let _ = fs::remove_file(previous.join(name));
    }
    Ok(())
}

/// Copies what was written for the present package to `aside`.
fn set_aside(root: &Path, aside: &Path) -> Result<(), String> {
    fs::create_dir(aside).map_err(|error| error.to_string())?;
    for (file, name) in WRITTEN {
        match fs::copy(root.join(file), aside.join(name)) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                return Err(format!("Could not copy {file}: {error}"));
            }
            _ => {}
        }
    }
    Ok(())
}

/// Puts the old version back after an exchange that did not get to its end, also
/// one that a power cut or a crash ended.
pub fn repair(root: &Path) -> Result<(), String> {
    let (app, aside, previous) = (root.join(PACKAGE), root.join(ASIDE), root.join(PREVIOUS));
    if !there(&aside) {
        return Ok(());
    }
    if there(&aside.join(PACKAGE)) {
        if there(&app) {
            // The one on its way in was the previous version, or a new one.
            if previous.is_dir() && !there(&previous.join(PACKAGE)) {
                rename(&app, &previous.join(PACKAGE))?;
            } else {
                clear(&app)?;
            }
        }
        rename(&aside.join(PACKAGE), &app)?;
    }
    for (file, name) in WRITTEN {
        if there(&aside.join(name)) {
            rename(&aside.join(name), &root.join(file))?;
        }
    }
    clear(&aside)
}

/// [`repair`] for every installed runtime, before any of them is looked at.
pub fn repair_all(data: &Path) {
    for id in runtime_install::installed_ids(data) {
        if let Err(error) = repair(&runtime_install::root(data, &id)) {
            eprintln!("The version of {id} before its last update could not be put back: {error}");
        }
    }
}

/// Makes the previous version the present one, and the other way round. Returns
/// the install folder.
pub fn go_back(data: &Path, id: &str) -> Result<PathBuf, String> {
    let root = runtime_install::root(data, id);
    let missing = "Its previous version is not here any more. Nothing was changed.";
    let kept = kept(data, id).ok_or(missing)?;
    let entry = kept.entry.clone().ok_or(missing)?;
    let from = root.join(PREVIOUS).join(PACKAGE);
    replace(
        &root,
        |app| rename(&from, app),
        || {
            runtime_install::write_launch_files(&root, &entry, &kept.release())?;
            storage::write_json(&root.join(RECORD), &kept).map_err(|error| error.to_string())
        },
    )?;
    Ok(root)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime_install::tests::release_and_package;
    use crate::runtime_install::{installed, place};
    use crate::runtime_list::entry;

    fn program(data: &Path) -> Vec<u8> {
        fs::read(runtime_install::root(data, "larpcity").join("app/bin/larp.exe")).unwrap()
    }

    fn install(data: &Path, tag: &str) {
        let (release, staged) = release_and_package(data, tag);
        place(data, entry("larpcity").unwrap(), &release, staged).unwrap();
    }

    fn tags(data: &Path) -> (String, Option<String>) {
        (
            installed(data, "larpcity").unwrap().tag,
            kept(data, "larpcity").map(|kept| kept.tag),
        )
    }

    #[test]
    fn the_replaced_version_is_kept_and_can_be_gone_back_to() {
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path();
        install(data, "v1.0.0");
        assert_eq!(tags(data), ("v1.0.0".into(), None));
        let root = runtime_install::root(data, "larpcity");
        fs::write(root.join("state/data/save.bin"), b"keep").unwrap();

        install(data, "v1.1.0");
        install(data, "v1.2.0");
        assert_eq!(tags(data), ("v1.2.0".into(), Some("v1.1.0".into())));

        for (now, before) in [("v1.1.0", "v1.2.0"), ("v1.2.0", "v1.1.0")] {
            assert_eq!(go_back(data, "larpcity"), Ok(root.clone()));
            assert_eq!(tags(data), (now.into(), Some(before.into())));
            assert_eq!(program(data), now.as_bytes());
            let descriptor = fs::read_to_string(root.join(DESCRIPTOR)).unwrap();
            assert!(descriptor.contains(now) && !descriptor.contains(before));
        }
        assert_eq!(fs::read(root.join("state/data/save.bin")).unwrap(), b"keep");
        let names = |folder: PathBuf| {
            let mut names: Vec<_> = fs::read_dir(folder)
                .unwrap()
                .map(|item| item.unwrap().file_name().into_string().unwrap())
                .collect();
            names.sort();
            names
        };
        assert_eq!(names(root.join(PREVIOUS)), ["app", RECORD]);
        assert!(!root.join(ASIDE).exists());

        assert!(remove(data, "larpcity").unwrap() > 0);
        assert_eq!(tags(data), ("v1.2.0".into(), None));
        assert!(go_back(data, "larpcity").unwrap_err().contains("not here"));
        assert_eq!(program(data), b"v1.2.0");
    }

    /// Whatever fails, and wherever a crash stops it, the old version is back.
    #[test]
    fn an_exchange_that_does_not_finish_changes_nothing() {
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path();
        install(data, "v1.0.0");
        install(data, "v1.1.0");
        let root = runtime_install::root(data, "larpcity");
        let wrapper = fs::read(root.join(WRAPPER)).unwrap();
        let descriptor = fs::read(root.join(DESCRIPTOR)).unwrap();
        let same = || {
            assert_eq!(tags(data), ("v1.1.0".into(), Some("v1.0.0".into())));
            assert_eq!(program(data), b"v1.1.0");
            assert_eq!(fs::read(root.join(WRAPPER)).unwrap(), wrapper);
            assert_eq!(fs::read(root.join(DESCRIPTOR)).unwrap(), descriptor);
            assert!(!root.join(ASIDE).exists());
        };
        let full = || Err::<(), String>("no space".into());
        let overwrite = || {
            for file in [WRAPPER, DESCRIPTOR, RECORD] {
                fs::write(root.join(file), b"{}").unwrap();
            }
        };
        assert_eq!(replace(&root, |_| full(), || Ok(())), full());
        same();
        let new = |app: &Path| fs::create_dir(app).map_err(|error| error.to_string());
        let failed = replace(&root, new, || {
            overwrite();
            full()
        });
        assert_eq!(failed, full());
        same();

        // A crash after every step: the package set aside, then the new one, or
        // the previous one, in its place, then the files.
        let crash = |incoming: Option<bool>| {
            set_aside(&root, &root.join(ASIDE)).unwrap();
            fs::rename(root.join("app"), root.join(ASIDE).join("app")).unwrap();
            match incoming {
                Some(true) => fs::create_dir(root.join("app")).unwrap(),
                Some(false) => {
                    fs::rename(root.join("previous/app"), root.join("app")).unwrap();
                }
                None => return,
            }
            overwrite();
        };
        for incoming in [None, Some(true), Some(false)] {
            crash(incoming);
            repair_all(data);
            same();
        }
        set_aside(&root, &root.join(ASIDE)).unwrap();
        repair_all(data);
        same();
    }
}

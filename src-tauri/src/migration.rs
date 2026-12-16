//! Additive migration of gameplay saves between isolated profiles.
//!
//! CNF keeps each save container as `saves/<title>/<user>/<container>/v<N>/` and treats the
//! highest committed version as the container. A migration therefore only ever adds a
//! complete newer `v<N>` beside the target's existing versions. It never deletes, replaces
//! or edits an existing file, skips every container the target already holds in a newer or
//! conflicting state, and leaves `settings.ini`, caches and every other file alone. The game
//! prunes the superseded version itself after it reads the new one.
//!
//! When the owner asks for it ("Use these saves anyway"), a container the target holds in
//! a newer or conflicting state is added too, as the version above every number the target
//! uses so the game loads it. The target's own versions are still never touched, and the
//! backup taken first is the way back if the game later prunes them.

use crate::adapters::SaveLayout;
use crate::storage::{self, Backup};
use serde::Serialize;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

const MAX_DEPTH: usize = 6;
const MAX_CONTAINERS: usize = 512;
const MAX_FILES_PER_VERSION: usize = 64;
const MAX_BYTES_PER_VERSION: u64 = 256 * 1024 * 1024;
pub const REASON: &str = "Before save migration";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Action {
    /// A newer complete version will be added beside the target's versions.
    Add,
    /// The target already holds these exact bytes.
    Identical,
    /// Nothing is copied. The reason says why the target was kept.
    Skip,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub container: String,
    pub action: Action,
    pub from_version: u64,
    pub to_version: Option<u64>,
    /// The version number an addition is written as.
    pub write_version: Option<u64>,
    /// Kept back because the target is newer or conflicts, and would be added by
    /// "Use these saves anyway".
    pub overridable: bool,
    pub bytes: u64,
    pub reason: String,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub items: Vec<Item>,
    pub additions: usize,
    /// Containers kept back only because the target is newer or conflicts.
    pub overridable: usize,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    pub plan: Plan,
    pub backup: Option<Backup>,
    pub copied: usize,
}

fn version_number(name: &str) -> Option<u64> {
    let digits = name.strip_prefix('v')?;
    (!digits.is_empty() && digits.len() <= 12 && digits.bytes().all(|b| b.is_ascii_digit()))
        .then(|| digits.parse().ok())
        .flatten()
}

/// Names a game wrote itself: letters, digits and a few separators. Rejects traversal.
fn safe_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 160
        && name != "."
        && name != ".."
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'~' | b'.'))
}

struct Version {
    number: u64,
    dir: PathBuf,
    bytes: u64,
    newest: i64,
}

/// A committed version holds a manifest and only regular files. Anything else is unreadable.
fn inspect(dir: &Path, number: u64) -> Option<Version> {
    let mut files = 0;
    let mut bytes = 0u64;
    let mut newest = 0i64;
    let mut manifest = false;
    for entry in fs::read_dir(dir).ok()? {
        let entry = entry.ok()?;
        let name = entry.file_name().into_string().ok()?;
        let metadata = fs::symlink_metadata(entry.path()).ok()?;
        if !metadata.is_file() || !safe_name(&name) {
            return None;
        }
        files += 1;
        bytes = bytes.checked_add(metadata.len())?;
        newest = newest.max(metadata.mtime());
        manifest |= name == "manifest";
        if files > MAX_FILES_PER_VERSION || bytes > MAX_BYTES_PER_VERSION {
            return None;
        }
    }
    manifest.then_some(Version {
        number,
        dir: dir.to_path_buf(),
        bytes,
        newest,
    })
}

/// The highest readable version, plus every occupied version number including unreadable
/// and half-written ones, which a new version must never collide with.
fn versions(container: &Path) -> io::Result<(Option<Version>, Vec<String>)> {
    let mut best: Option<Version> = None;
    let mut occupied = vec![];
    for entry in fs::read_dir(container)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let base = name.strip_suffix(".new").unwrap_or(&name);
        let Some(number) = version_number(base) else {
            continue;
        };
        occupied.push(name.clone());
        if name.ends_with(".new") || !fs::symlink_metadata(entry.path())?.is_dir() {
            continue;
        }
        if best.as_ref().is_none_or(|current| number > current.number)
            && let Some(version) = inspect(&entry.path(), number)
        {
            best = Some(version);
        }
    }
    Ok((best, occupied))
}

/// Container directories below `saves/`, as paths relative to it.
fn containers(saves: &Path) -> io::Result<Vec<PathBuf>> {
    fn walk(
        root: &Path,
        relative: &Path,
        depth: usize,
        found: &mut Vec<PathBuf>,
    ) -> io::Result<()> {
        let mut has_version = false;
        let mut children = vec![];
        for entry in fs::read_dir(root.join(relative))? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if !fs::symlink_metadata(entry.path())?.is_dir() {
                continue;
            }
            if version_number(name.strip_suffix(".new").unwrap_or(&name)).is_some() {
                has_version = true;
            } else if safe_name(&name) {
                children.push(name);
            }
        }
        if has_version {
            found.push(relative.to_path_buf());
        } else if depth < MAX_DEPTH {
            children.sort();
            for name in children {
                walk(root, &relative.join(name), depth + 1, found)?;
            }
        }
        if found.len() > MAX_CONTAINERS {
            return Err(io::Error::other("Too many save containers to migrate"));
        }
        Ok(())
    }
    let mut found = vec![];
    if saves.is_dir() {
        walk(saves, Path::new(""), 0, &mut found)?;
    }
    found.sort();
    Ok(found)
}

fn digest(dir: &Path) -> io::Result<String> {
    use sha2::{Digest, Sha256};
    let mut names = fs::read_dir(dir)?
        .map(|entry| entry.map(|e| e.file_name()))
        .collect::<io::Result<Vec<_>>>()?;
    names.sort();
    let mut hash = Sha256::new();
    for name in names {
        let mut file = storage::regular_file(&dir.join(&name))?;
        let mut contents = vec![];
        file.read_to_end(&mut contents)?;
        hash.update((name.len() as u64).to_le_bytes());
        hash.update(name.as_encoded_bytes());
        hash.update((contents.len() as u64).to_le_bytes());
        hash.update(&contents);
    }
    Ok(format!("{:x}", hash.finalize()))
}

fn lone_skip(container: &Path, from: u64, to: Option<u64>, bytes: u64, reason: &str) -> Item {
    Item {
        container: container.display().to_string(),
        action: Action::Skip,
        from_version: from,
        to_version: to,
        write_version: None,
        overridable: false,
        bytes,
        reason: reason.into(),
    }
}

fn saves_root(profile: &Path, layout: &SaveLayout) -> PathBuf {
    if layout.namespace().is_empty() {
        profile.to_path_buf()
    } else {
        profile.join(layout.namespace())
    }
}

/// The version number above every one the target uses, including unreadable and
/// half-written versions.
fn next_free(occupied: &[String]) -> io::Result<u64> {
    occupied
        .iter()
        .filter_map(|name| version_number(name.strip_suffix(".new").unwrap_or(name)))
        .max()
        .unwrap_or(0)
        .checked_add(1)
        .ok_or_else(|| io::Error::other("The target's save version is too high"))
}

/// Decides, per container, what a migration would do. Reads only. With `anyway`, a
/// container the target holds in a newer or conflicting state is added above it.
pub fn plan(source: &Path, target: &Path, layout: &SaveLayout, anyway: bool) -> io::Result<Plan> {
    if !layout.numbered() {
        return Err(io::Error::other(
            "This runtime's save layout does not support versioned migration",
        ));
    }
    if fs::canonicalize(source)? == fs::canonicalize(target)? {
        return Err(io::Error::other("Source and target are the same profile"));
    }
    let source_saves = saves_root(source, layout);
    let target_saves = saves_root(target, layout);
    let mut plan = Plan::default();
    for relative in containers(&source_saves)? {
        let Some(newest) = versions(&source_saves.join(&relative))?.0 else {
            plan.items.push(lone_skip(
                &relative,
                0,
                None,
                0,
                "The source has no complete committed version",
            ));
            continue;
        };
        let destination = target_saves.join(&relative);
        let mut item = Item {
            container: relative.display().to_string(),
            action: Action::Add,
            from_version: newest.number,
            to_version: None,
            write_version: Some(newest.number),
            overridable: false,
            bytes: newest.bytes,
            reason: "The target has no save in this container".into(),
        };
        match fs::symlink_metadata(&destination) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
            Ok(metadata) if !metadata.is_dir() => {
                item.action = Action::Skip;
                item.reason = "The target path is not a directory".into();
            }
            Ok(_) => {
                let (held, occupied) = versions(&destination)?;
                let name = format!("v{}", newest.number);
                match held {
                    None if occupied.is_empty() => {}
                    None => {
                        item.action = Action::Skip;
                        item.reason = "The target holds only unreadable versions".into();
                    }
                    Some(held) => {
                        item.to_version = Some(held.number);
                        if occupied
                            .iter()
                            .any(|used| used == &name || used == &format!("{name}.new"))
                        {
                            item.action = if held.number == newest.number
                                && digest(&held.dir)? == digest(&newest.dir)?
                            {
                                item.reason = "The target already holds this exact save".into();
                                Action::Identical
                            } else {
                                item.reason = format!(
                                    "The target already uses v{}. It was kept unchanged.",
                                    newest.number
                                );
                                Action::Skip
                            };
                        } else if newest.number < held.number {
                            item.action = Action::Skip;
                            item.reason =
                                format!("The target has a higher version (v{})", held.number);
                        } else if newest.newest < held.newest {
                            item.action = Action::Skip;
                            item.reason = "The target save was written more recently".into();
                        } else {
                            item.reason = format!(
                                "Newer than the target's v{}. The older version stays until the game replaces it.",
                                held.number
                            );
                        }
                        // A save copied in earlier under the next free number keeps its
                        // bytes, so it is the same save whatever number it carries.
                        if item.action == Action::Skip && digest(&held.dir)? == digest(&newest.dir)?
                        {
                            item.action = Action::Identical;
                            item.reason = format!(
                                "The target's v{} already holds this exact save",
                                held.number
                            );
                        }
                        if item.action == Action::Skip {
                            item.overridable = true;
                            if anyway {
                                let number = next_free(&occupied)?;
                                item.action = Action::Add;
                                item.write_version = Some(number);
                                item.reason = format!(
                                    "Added as v{number} above the target's v{}. The game loads it instead of the target's own save.",
                                    held.number
                                );
                            }
                        }
                    }
                }
            }
        }
        if item.action != Action::Add {
            item.write_version = None;
        }
        plan.additions += usize::from(item.action == Action::Add);
        plan.overridable += usize::from(item.overridable);
        plan.items.push(item);
    }
    Ok(plan)
}

fn copy_version(source: &Path, staging: &Path) -> io::Result<()> {
    fs::create_dir(staging)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let mut input = storage::regular_file(&entry.path())?;
        let size = input.metadata()?.len();
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(staging.join(entry.file_name()))?;
        if io::copy(&mut (&mut input).take(size + 1), &mut output)? != size {
            return Err(io::Error::other("A save file changed while copying"));
        }
        output.flush()?;
        output.sync_all()?;
    }
    File::open(staging)?.sync_all()
}

/// Creates missing directories one level at a time so a symlink can never redirect them.
fn ensure_container(root: &Path, relative: &Path) -> io::Result<PathBuf> {
    let mut cursor = root.to_path_buf();
    for component in relative.components() {
        cursor.push(component);
        match fs::symlink_metadata(&cursor) {
            Ok(metadata) if metadata.is_dir() => {}
            Ok(_) => return Err(io::Error::other("Unsafe save directory")),
            Err(error) if error.kind() == io::ErrorKind::NotFound => fs::create_dir(&cursor)?,
            Err(error) => return Err(error),
        }
    }
    Ok(cursor)
}

/// Commits a staging directory without ever replacing an existing directory.
/// A plain `rename` replaces an empty directory, which would let a concurrent
/// writer lose the version it created.
fn rename_noreplace(from: &Path, to: &Path) -> io::Result<()> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let from = CString::new(from.as_os_str().as_bytes()).map_err(io::Error::other)?;
    let to = CString::new(to.as_os_str().as_bytes()).map_err(io::Error::other)?;
    if unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            from.as_ptr(),
            libc::AT_FDCWD,
            to.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    } == 0
    {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    match error.raw_os_error() {
        Some(libc::EEXIST) => Err(io::Error::other(
            "The target gained this version during migration. Nothing was replaced.",
        )),
        Some(libc::EINVAL) | Some(libc::ENOSYS) => Err(io::Error::other(
            "This save filesystem does not support a safe no-replace rename",
        )),
        _ => Err(error),
    }
}

/// Backs up the target, then adds every planned version. Each version is staged as
/// `v<N>.new`, verified byte for byte, and committed with a single rename.
pub fn migrate(
    app: &Path,
    source: &Path,
    target: &Path,
    target_profile: &str,
    layout: &SaveLayout,
    anyway: bool,
) -> io::Result<Outcome> {
    let plan = plan(source, target, layout, anyway)?;
    if plan.additions == 0 {
        return Ok(Outcome {
            plan,
            backup: None,
            copied: 0,
        });
    }
    let backup = storage::backup(app, target, target_profile, REASON)?;
    let source_saves = saves_root(source, layout);
    let mut copied = 0;
    for item in plan.items.iter().filter(|item| item.action == Action::Add) {
        let relative = Path::new(&item.container);
        let newest = versions(&source_saves.join(relative))?
            .0
            .filter(|version| version.number == item.from_version)
            .ok_or_else(|| io::Error::other("The source save changed during migration"))?;
        // A runtime that was never played has no save namespace yet: create
        // it from the profile root, one checked level at a time.
        let container = ensure_container(target, &Path::new(layout.namespace()).join(relative))?;
        let number = item
            .write_version
            .ok_or_else(|| io::Error::other("A planned save has no version number"))?;
        let name = format!("v{number}");
        let committed = container.join(&name);
        let staging = container.join(format!("{name}.new"));
        if fs::symlink_metadata(&committed).is_ok() || fs::symlink_metadata(&staging).is_ok() {
            return Err(io::Error::other(
                "The target gained this version during migration. Nothing was replaced.",
            ));
        }
        let result = copy_version(&newest.dir, &staging).and_then(|()| {
            if digest(&staging)? != digest(&newest.dir)? {
                return Err(io::Error::other("Copied save differs from its source"));
            }
            // renameat2 without a replace flag would overwrite an empty directory silently,
            // so refuse to race an existing name even though the check above passed.
            rename_noreplace(&staging, &committed)?;
            File::open(&container)?.sync_all()
        });
        if let Err(error) = result {
            let _ = fs::remove_dir_all(&staging);
            return Err(io::Error::other(format!(
                "{error}. {copied} container(s) were added. The pre-migration backup is {}.",
                backup.id
            )));
        }
        copied += 1;
    }
    Ok(Outcome {
        plan,
        backup: Some(backup),
        copied,
    })
}

/// Newest modification time of any save file, used to suggest the latest profile.
pub fn newest_save(profile: &Path, layout: &SaveLayout) -> Option<u64> {
    let saves = saves_root(profile, layout);
    let mut newest = None::<i64>;
    let mut pending = vec![(saves, 0usize)];
    let mut seen = 0;
    while let Some((dir, depth)) = pending.pop() {
        for entry in fs::read_dir(&dir).ok()?.flatten() {
            seen += 1;
            if seen > 5000 {
                return newest.map(|n| n.max(0) as u64);
            }
            let Ok(metadata) = fs::symlink_metadata(entry.path()) else {
                continue;
            };
            if metadata.is_dir() && depth < MAX_DEPTH + 2 {
                pending.push((entry.path(), depth + 1));
            } else if metadata.is_file() {
                newest = Some(newest.map_or(metadata.mtime(), |n| n.max(metadata.mtime())));
            }
        }
    }
    newest.map(|n| n.max(0) as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    const CONTAINER: &str = "7952987A/saves/0009000000000001/user/SARC0015~abc";

    fn layout() -> SaveLayout {
        SaveLayout {
            namespace: Some("7952987A/saves".into()),
            versioning: Some(crate::adapters::SaveVersioning::Numbered),
        }
    }

    fn write_version(profile: &Path, container: &str, number: u64, data: &[u8]) {
        let dir = profile.join(container).join(format!("v{number}"));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("0"), data).unwrap();
        fs::write(dir.join("manifest"), format!("manifest {number}")).unwrap();
    }

    fn fixture() -> (tempfile::TempDir, PathBuf, PathBuf, PathBuf) {
        let root = tempfile::tempdir().unwrap();
        let (source, target, app) = (
            root.path().join("source"),
            root.path().join("target"),
            root.path().join("app"),
        );
        fs::create_dir_all(&source).unwrap();
        fs::create_dir_all(&target).unwrap();
        (root, source, target, app)
    }

    fn tree(path: &Path) -> Vec<(String, Vec<u8>)> {
        let mut out = vec![];
        let mut pending = vec![path.to_path_buf()];
        while let Some(dir) = pending.pop() {
            for entry in fs::read_dir(dir).unwrap().flatten() {
                if entry.file_type().unwrap().is_dir() {
                    pending.push(entry.path());
                } else {
                    out.push((
                        entry
                            .path()
                            .strip_prefix(path)
                            .unwrap()
                            .display()
                            .to_string(),
                        fs::read(entry.path()).unwrap(),
                    ));
                }
            }
        }
        out.sort();
        out
    }

    #[test]
    fn newer_version_is_added_beside_the_old_one_after_a_backup() {
        let (_root, source, target, app) = fixture();
        write_version(&target, CONTAINER, 3, b"old");
        write_version(&source, CONTAINER, 13, b"latest");
        write_version(
            &source,
            "7952987A/saves/0009000000000001/user/New~1",
            1,
            b"fresh",
        );
        let before = tree(&target);
        let outcome = migrate(&app, &source, &target, "cnf-v123", &layout(), false).unwrap();
        assert_eq!(outcome.copied, 2);
        assert_eq!(outcome.backup.as_ref().unwrap().reason, REASON);
        // The previous version and every other byte are untouched.
        let after = tree(&target);
        for entry in &before {
            assert!(after.contains(entry), "{}", entry.0);
        }
        assert_eq!(after.len(), before.len() + 4);
        assert_eq!(
            fs::read(target.join(CONTAINER).join("v13/0")).unwrap(),
            b"latest"
        );
        // The backup holds the pre-migration target only.
        let saved = app
            .join("backups")
            .join(&outcome.backup.unwrap().id)
            .join("data");
        assert_eq!(tree(&saved), before);
        // Running again changes nothing.
        let again = migrate(&app, &source, &target, "cnf-v123", &layout(), false).unwrap();
        assert_eq!(again.copied, 0);
        assert!(again.backup.is_none());
        assert_eq!(tree(&target), after);
    }

    #[test]
    fn existing_saves_are_never_replaced() {
        let (_root, source, target, app) = fixture();
        // Same version number with different bytes: a conflict, not an overwrite.
        write_version(&source, CONTAINER, 5, b"source");
        write_version(&target, CONTAINER, 5, b"target");
        let item = &plan(&source, &target, &layout(), false).unwrap().items[0];
        assert_eq!(item.action, Action::Skip);
        // The target is ahead.
        let other = "7952987A/saves/0009000000000001/user/Player~1";
        write_version(&source, other, 2, b"source");
        write_version(&target, other, 9, b"target");
        // A target with an identical save is reported, not rewritten.
        let same = "7952987A/saves/0009000000000001/user/Same~1";
        write_version(&source, same, 4, b"same");
        write_version(&target, same, 4, b"same");
        let actions: Vec<_> = plan(&source, &target, &layout(), false)
            .unwrap()
            .items
            .iter()
            .map(|item| {
                (
                    item.container.rsplit('/').next().unwrap().to_owned(),
                    item.action,
                )
            })
            .collect();
        assert!(actions.contains(&("Player~1".into(), Action::Skip)));
        assert!(actions.contains(&("Same~1".into(), Action::Identical)));
        assert_eq!(
            plan(&source, &target, &layout(), false).unwrap().additions,
            0
        );
        let before = tree(&target);
        assert_eq!(
            migrate(&app, &source, &target, "cnf-v123", &layout(), false)
                .unwrap()
                .copied,
            0
        );
        assert_eq!(tree(&target), before);
        assert!(!app.join("backups").exists());
    }

    #[test]
    fn source_saves_older_than_the_target_are_kept_back() {
        let (_root, source, target, _app) = fixture();
        write_version(&source, CONTAINER, 13, b"source");
        write_version(&target, CONTAINER, 3, b"target");
        // Age the source version so the target's save is the more recent write.
        age_files(&source.join(CONTAINER).join("v13"), 1_000_000);
        let plan = plan(&source, &target, &layout(), false).unwrap();
        assert_eq!(plan.items[0].action, Action::Skip);
        assert!(plan.items[0].reason.contains("more recently"));
    }

    #[test]
    fn saves_used_anyway_are_added_above_the_target_after_a_backup() {
        let (_root, source, target, app) = fixture();
        // The target was played fresh: a higher version, a more recent write and a
        // clashing number, the three cases an ordinary copy keeps back.
        let player = "7952987A/saves/0009000000000001/user/Player~1";
        write_version(&source, player, 10, b"real progress");
        write_version(&target, player, 15, b"fresh game");
        write_version(&source, CONTAINER, 13, b"source");
        write_version(&target, CONTAINER, 3, b"target");
        age_files(&source.join(CONTAINER).join("v13"), 1_000_000);
        let settings = "7952987A/saves/0009000000000001/user/Settings~1";
        write_version(&source, settings, 1, b"source");
        write_version(&target, settings, 1, b"target");
        // A half-written leftover above the held version is never collided with.
        fs::create_dir_all(target.join(settings).join("v6.new")).unwrap();

        let ordinary = plan(&source, &target, &layout(), false).unwrap();
        assert_eq!((ordinary.additions, ordinary.overridable), (0, 3));
        assert!(
            ordinary
                .items
                .iter()
                .all(|item| item.write_version.is_none())
        );

        let before = tree(&target);
        let outcome = migrate(&app, &source, &target, "bogdy", &layout(), true).unwrap();
        assert_eq!(outcome.copied, 3);
        let saved = app
            .join("backups")
            .join(&outcome.backup.unwrap().id)
            .join("data");
        assert_eq!(tree(&saved), before, "the target was backed up first");
        let after = tree(&target);
        assert!(before.iter().all(|entry| after.contains(entry)));
        assert_eq!(
            fs::read(target.join(player).join("v16/0")).unwrap(),
            b"real progress"
        );
        assert_eq!(
            fs::read(target.join(CONTAINER).join("v4/0")).unwrap(),
            b"source"
        );
        assert_eq!(
            fs::read(target.join(settings).join("v7/0")).unwrap(),
            b"source"
        );

        // The copied saves are now the target's newest, so nothing is left to add.
        let again = plan(&source, &target, &layout(), true).unwrap();
        assert_eq!(again.additions, 0);
    }

    fn age_files(dir: &Path, seconds: i64) {
        for entry in fs::read_dir(dir).unwrap().flatten() {
            let times = [
                libc::timespec {
                    tv_sec: seconds,
                    tv_nsec: 0,
                },
                libc::timespec {
                    tv_sec: seconds,
                    tv_nsec: 0,
                },
            ];
            let path = std::ffi::CString::new(entry.path().as_os_str().as_encoded_bytes()).unwrap();
            let status =
                unsafe { libc::utimensat(libc::AT_FDCWD, path.as_ptr(), times.as_ptr(), 0) };
            assert_eq!(status, 0);
        }
    }

    #[test]
    fn unreadable_or_unsafe_sources_are_never_copied() {
        let (_root, source, target, app) = fixture();
        let broken = "7952987A/saves/0009000000000001/user/Broken~1";
        write_version(&source, broken, 4, b"data");
        fs::remove_file(source.join(broken).join("v4/manifest")).unwrap();
        let linked = "7952987A/saves/0009000000000001/user/Linked~1";
        write_version(&source, linked, 4, b"data");
        symlink("/etc/passwd", source.join(linked).join("v4/1")).unwrap();
        let outcome = migrate(&app, &source, &target, "cnf-v123", &layout(), false).unwrap();
        assert_eq!(outcome.copied, 0);
        assert!(
            outcome
                .plan
                .items
                .iter()
                .all(|item| item.action == Action::Skip)
        );
        assert!(!target.join("7952987A").exists());
    }

    #[test]
    fn a_symlinked_target_directory_is_refused_and_a_staged_leftover_blocks_the_version() {
        let (root, source, target, app) = fixture();
        write_version(&source, CONTAINER, 7, b"data");
        let elsewhere = root.path().join("elsewhere");
        fs::create_dir(&elsewhere).unwrap();
        fs::create_dir_all(target.join("7952987A")).unwrap();
        symlink(&elsewhere, target.join("7952987A/saves")).unwrap();
        assert!(migrate(&app, &source, &target, "cnf-v123", &layout(), false).is_err());
        assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 0);
        fs::remove_file(target.join("7952987A/saves")).unwrap();
        // A half-written version from an interrupted run is left for the game to clean.
        fs::create_dir_all(target.join(CONTAINER).join("v7.new")).unwrap();
        write_version(&target, CONTAINER, 2, b"older");
        let plan = plan(&source, &target, &layout(), false).unwrap();
        assert_eq!(plan.items[0].action, Action::Skip);
        assert_eq!(plan.additions, 0);
    }

    /// Size and nanosecond modification time of every file below `root`, sorted.
    /// Used to prove that a live profile was never opened for writing.
    fn fingerprint(root: &Path) -> Vec<(String, u64, i64, i64)> {
        let mut out = vec![];
        let mut pending = vec![root.to_path_buf()];
        while let Some(dir) = pending.pop() {
            for entry in fs::read_dir(&dir).unwrap().flatten() {
                let path = entry.path();
                let metadata = fs::symlink_metadata(&path).unwrap();
                if metadata.is_dir() {
                    pending.push(path);
                } else {
                    out.push((
                        path.strip_prefix(root).unwrap().display().to_string(),
                        metadata.len(),
                        metadata.mtime(),
                        metadata.mtime_nsec(),
                    ));
                }
            }
        }
        out.sort();
        out
    }

    #[test]
    #[ignore = "reads the real profiles; works only on temporary copies"]
    fn real_profiles_migrate_additively_on_copies() {
        let runtime =
            PathBuf::from(std::env::var_os("HOME").unwrap()).join("Games/cnf-eval/runtime/state");
        let (live_source, live_target) =
            (runtime.join("data-v118-stream"), runtime.join("data-v123"));
        let live_before = (fingerprint(&live_source), fingerprint(&live_target));
        let work = tempfile::tempdir().unwrap();
        let copy = |name: &str| {
            let to = work.path().join(name);
            let status = std::process::Command::new("cp")
                .arg("-a")
                .arg(runtime.join(name))
                .arg(&to)
                .status()
                .unwrap();
            assert!(status.success());
            to
        };
        let (source, target) = (copy("data-v118-stream"), copy("data-v123"));
        let app = work.path().join("app");
        let layout = layout();
        let before = tree(&target);
        let initial = plan(&source, &target, &layout, false).unwrap().additions;
        for item in &plan(&source, &target, &layout, false).unwrap().items {
            println!(
                "{:?} {} v{} -> {:?}: {}",
                item.action,
                item.container.rsplit('/').next().unwrap(),
                item.from_version,
                item.to_version,
                item.reason
            );
        }

        // The live profiles converge over time, so the additive path must not
        // depend on how far apart they happen to be. Duplicate one complete real
        // save container inside the source copy only: the target copy then holds
        // a save it does not have, whatever the live state is.
        let saves = saves_root(&source, &layout);
        let container = containers(&saves)
            .unwrap()
            .into_iter()
            .find(|relative| versions(&saves.join(relative)).unwrap().0.is_some())
            .expect("the real profile holds a complete save container");
        let donor = saves
            .join(container.parent().unwrap())
            .join("Additive~real-profile");
        assert!(!donor.exists(), "the donor name must stay unique");
        let status = std::process::Command::new("cp")
            .arg("-a")
            .arg(saves.join(&container))
            .arg(&donor)
            .status()
            .unwrap();
        assert!(status.success());
        let donor_relative = donor.strip_prefix(&source).unwrap().to_path_buf();

        let planned = plan(&source, &target, &layout, false).unwrap();
        assert_eq!(planned.additions, initial + 1);
        let outcome = migrate(&app, &source, &target, "cnf-v123", &layout, false).unwrap();
        assert_eq!(outcome.copied, planned.additions);
        assert!(outcome.backup.is_some(), "a pre-migration backup was taken");

        let after = tree(&target);
        // Nothing that the target already held was deleted or rewritten.
        assert!(before.iter().all(|entry| after.contains(entry)));
        assert!(after.len() > before.len());
        // The added save arrived byte for byte.
        for (name, bytes) in tree(&donor) {
            let relative = donor_relative.join(name).display().to_string();
            assert_eq!(
                after
                    .iter()
                    .find(|(path, _)| *path == relative)
                    .map(|(_, stored)| stored),
                Some(&bytes),
                "the added save arrived byte for byte"
            );
        }

        // Adding the same save again changes nothing.
        let again = migrate(&app, &source, &target, "cnf-v123", &layout, false).unwrap();
        assert_eq!(again.copied, 0);
        assert_eq!(tree(&target), after);

        // The live profiles were never opened for writing.
        assert_eq!(
            (fingerprint(&live_source), fingerprint(&live_target)),
            live_before
        );
        assert!(live_target.is_dir());
    }

    #[test]
    fn a_profile_cannot_migrate_into_itself_and_the_latest_save_is_found() {
        let (_root, source, target, _app) = fixture();
        write_version(&source, CONTAINER, 1, b"data");
        assert!(plan(&source, &source, &layout(), false).is_err());
        assert!(newest_save(&target, &layout()).is_none());
        assert!(newest_save(&source, &layout()).is_some());
        assert_eq!(version_number("v13"), Some(13));
        assert_eq!(version_number("v13.new"), None);
        assert_eq!(version_number("vx"), None);
        assert!(!safe_name("../x") && !safe_name("") && safe_name("Player~333dc56ddffd8ea0"));
    }

    #[test]
    fn committing_a_version_never_replaces_an_existing_directory() {
        let dir = tempfile::tempdir().unwrap();
        let staged = dir.path().join("v3.new");
        let committed = dir.path().join("v3");
        fs::create_dir(&staged).unwrap();
        fs::write(staged.join("save"), b"staged").unwrap();
        assert!(rename_noreplace(&staged, &committed).is_ok());
        assert_eq!(fs::read(committed.join("save")).unwrap(), b"staged");

        let second = dir.path().join("v4.new");
        let existing = dir.path().join("v4");
        fs::create_dir(&second).unwrap();
        fs::create_dir(&existing).unwrap();
        let error = rename_noreplace(&second, &existing).unwrap_err();
        assert!(
            error.to_string().contains("Nothing was replaced"),
            "{error}"
        );
        assert!(existing.is_dir() && second.is_dir());
    }
}

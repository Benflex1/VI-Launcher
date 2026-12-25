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
/// Folders searched at most for saves, so a large folder picked by mistake fails fast.
const MAX_FOLDERS: usize = 20_000;
/// How deep an imported folder is searched: deep enough for a runtime's whole state folder.
const IMPORT_DEPTH: usize = 9;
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

/// Container directories below `saves`, as paths relative to it, searched up to
/// `max_depth` levels deep.
fn containers(saves: &Path, max_depth: usize) -> io::Result<Vec<PathBuf>> {
    struct Walk {
        found: Vec<PathBuf>,
        visited: usize,
        max_depth: usize,
    }
    fn walk(root: &Path, relative: &Path, depth: usize, state: &mut Walk) -> io::Result<()> {
        state.visited += 1;
        if state.visited > MAX_FOLDERS {
            return Err(io::Error::other(
                "This folder is too large to search for saves. Choose the save folder itself.",
            ));
        }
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
            state.found.push(relative.to_path_buf());
        } else if depth < state.max_depth {
            children.sort();
            for name in children {
                walk(root, &relative.join(name), depth + 1, state)?;
            }
        }
        if state.found.len() > MAX_CONTAINERS {
            return Err(io::Error::other("Too many save containers to migrate"));
        }
        Ok(())
    }
    let mut state = Walk {
        found: vec![],
        visited: 0,
        max_depth,
    };
    if saves.is_dir() {
        walk(saves, Path::new(""), 0, &mut state)?;
    }
    state.found.sort();
    Ok(state.found)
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

/// One save container a migration reads from.
#[derive(Clone, Debug)]
pub struct SourceSave {
    /// Where the save goes, relative to the target's save namespace.
    pub relative: PathBuf,
    pub origin: Origin,
}

#[derive(Clone, Debug)]
pub enum Origin {
    /// A container folder. Its highest committed `v<N>` is the save.
    Container(PathBuf),
    /// One save version the user picked. `number` is its `v<N>` when the folder is
    /// named that way; without one, only the write times can say which save is newer.
    Version { dir: PathBuf, number: Option<u64> },
}

impl Origin {
    fn numbered(&self) -> bool {
        !matches!(self, Self::Version { number: None, .. })
    }

    fn newest(&self) -> io::Result<Option<Version>> {
        match self {
            Self::Container(dir) => Ok(versions(dir)?.0),
            Self::Version { dir, number } => Ok(inspect(dir, number.unwrap_or(0))),
        }
    }
}

/// The containers of another profile's saves, kept at the same place in the target.
fn profile_sources(source: &Path, layout: &SaveLayout) -> io::Result<Vec<SourceSave>> {
    let saves = saves_root(source, layout);
    Ok(containers(&saves, MAX_DEPTH)?
        .into_iter()
        .map(|relative| SourceSave {
            origin: Origin::Container(saves.join(&relative)),
            relative,
        })
        .collect())
}

fn check_layout(layout: &SaveLayout) -> io::Result<()> {
    if layout.numbered() {
        Ok(())
    } else {
        Err(io::Error::other(
            "This runtime's save layout does not support versioned migration",
        ))
    }
}

/// Decides, per container, what a migration would do. Reads only. With `anyway`, a
/// container the target holds in a newer or conflicting state is added above it.
pub fn plan(source: &Path, target: &Path, layout: &SaveLayout, anyway: bool) -> io::Result<Plan> {
    check_layout(layout)?;
    let source_dir = fs::canonicalize(source)?;
    match fs::canonicalize(target) {
        Ok(target) if target == source_dir => {
            return Err(io::Error::other("Source and target are the same profile"));
        }
        // A runtime that never started may have no save folder yet.
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    plan_sources(&profile_sources(source, layout)?, target, layout, anyway)
}

/// [`plan`] for any list of sources. Every source gets exactly one item, in order.
pub fn plan_sources(
    sources: &[SourceSave],
    target: &Path,
    layout: &SaveLayout,
    anyway: bool,
) -> io::Result<Plan> {
    check_layout(layout)?;
    let target_saves = saves_root(target, layout);
    let mut plan = Plan::default();
    for source in sources {
        let relative = &source.relative;
        let Some(newest) = source.origin.newest()? else {
            plan.items.push(lone_skip(
                relative,
                0,
                None,
                0,
                "The source has no complete committed version",
            ));
            continue;
        };
        let numbered = source.origin.numbered();
        let destination = target_saves.join(relative);
        let mut item = Item {
            container: relative.display().to_string(),
            action: Action::Add,
            from_version: newest.number,
            to_version: None,
            // A save without a number starts the container at v1.
            write_version: Some(if numbered { newest.number } else { 1 }),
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
                        if !numbered {
                            // Only the write times can order a save without a number.
                            if digest(&held.dir)? == digest(&newest.dir)? {
                                item.action = Action::Identical;
                                item.reason = format!(
                                    "The target's v{} already holds this exact save",
                                    held.number
                                );
                            } else if newest.newest < held.newest {
                                item.action = Action::Skip;
                                item.reason = "The target save was written more recently".into();
                            } else {
                                let number = next_free(&occupied)?;
                                item.write_version = Some(number);
                                item.reason = format!(
                                    "Newer than the target's v{}. Added as v{number}; the older version stays until the game replaces it.",
                                    held.number
                                );
                            }
                        } else if occupied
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

/// The 64-bit FNV-1a hash the game appends to a container's name (`Player~333dc56ddffd8ea0`).
fn fnv1a64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// `<slot>~<16 hex digits>`, the name the game gives a save container.
fn container_name(name: &str) -> bool {
    name.split_once('~').is_some_and(|(slot, hash)| {
        !slot.is_empty()
            && slot.len() <= 64
            && slot.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            && hash.len() == 16
            && hash.bytes().all(|b| b.is_ascii_hexdigit())
    })
}

/// The container a save version belongs to, from the slot name its manifest starts with.
fn manifest_container(version: &Path) -> io::Result<String> {
    let unreadable = || io::Error::other("The launcher cannot tell which save slot this save is");
    let mut bytes = vec![];
    storage::regular_file(&version.join("manifest"))?
        .take(4096)
        .read_to_end(&mut bytes)?;
    let length = bytes
        .get(..4)
        .map(|prefix| u32::from_le_bytes([prefix[0], prefix[1], prefix[2], prefix[3]]) as usize)
        .ok_or_else(unreadable)?;
    let slot = bytes
        .get(4..4 + length)
        .filter(|slot| {
            (1..=64).contains(&slot.len())
                && slot.iter().all(|b| b.is_ascii_alphanumeric() || *b == b'_')
        })
        .ok_or_else(unreadable)?;
    Ok(format!(
        "{}~{:016x}",
        String::from_utf8_lossy(slot),
        fnv1a64(slot)
    ))
}

fn file_name(path: &Path) -> Option<&str> {
    path.file_name().and_then(|name| name.to_str())
}

/// Where an imported container goes in the target: below the target's own player
/// folder (`<title>/<user>`), or the source's when the target has none yet.
fn place(parents: &[PathBuf], own: Option<&Path>, container: &str) -> io::Result<PathBuf> {
    match parents {
        [parent] => Ok(parent.join(container)),
        [] => own.map(|parent| parent.join(container)).ok_or_else(|| {
            io::Error::other(
                "This profile has no save folder yet. Play this runtime once, then import again.",
            )
        }),
        _ => own
            .filter(|own| parents.iter().any(|parent| parent == own))
            .map(|parent| parent.join(container))
            .ok_or_else(|| {
                io::Error::other(
                    "This profile holds saves of more than one player, so the launcher cannot tell where these belong.",
                )
            }),
    }
}

/// The last two folders above a container, its `<title>/<user>`.
fn player_folder(relative: &Path) -> Option<PathBuf> {
    let parts = relative.parent()?.components().collect::<Vec<_>>();
    (parts.len() >= 2).then(|| parts[parts.len() - 2..].iter().collect())
}

/// Finds the saves in a folder or file the user picked, and where each goes in the
/// target. The pick may be a whole profile or save folder, one save container, one
/// save version, or a file inside a save version. Reads only.
pub fn import_sources(
    picked: &Path,
    target: &Path,
    layout: &SaveLayout,
) -> io::Result<Vec<SourceSave>> {
    check_layout(layout)?;
    let picked = fs::canonicalize(picked)?;
    let dir = if fs::metadata(&picked)?.is_file() {
        picked
            .parent()
            .ok_or_else(|| io::Error::other("Choose a save file inside its folder"))?
            .to_path_buf()
    } else {
        picked
    };
    if let Ok(target) = fs::canonicalize(target)
        && (dir.starts_with(&target) || target.starts_with(&dir))
    {
        return Err(io::Error::other(
            "This folder holds the saves of the profile you are adding to. Choose another one.",
        ));
    }
    let target_saves = saves_root(target, layout);
    let mut parents = containers(&target_saves, MAX_DEPTH)?
        .iter()
        .filter_map(|relative| relative.parent().map(Path::to_path_buf))
        .collect::<Vec<_>>();
    parents.sort();
    parents.dedup();

    // One save version: a folder of save files with a manifest.
    if inspect(&dir, 0).is_some() {
        let number = file_name(&dir).and_then(version_number);
        let parent = dir
            .parent()
            .and_then(file_name)
            .filter(|name| container_name(name));
        let container = match (number, parent) {
            (Some(_), Some(parent)) => parent.to_owned(),
            _ => manifest_container(&dir)?,
        };
        return Ok(vec![SourceSave {
            relative: place(&parents, None, &container)?,
            origin: Origin::Version { dir, number },
        }]);
    }
    let found = containers(&dir, IMPORT_DEPTH)?;
    if found.is_empty() {
        return Err(io::Error::other("No saves were found there"));
    }
    let mut sources: Vec<SourceSave> = vec![];
    for relative in found {
        let path = dir.join(&relative);
        let name = match file_name(&path).filter(|name| container_name(name)) {
            Some(name) => name.to_owned(),
            None => match versions(&path)?.0 {
                Some(version) => manifest_container(&version.dir)?,
                None => continue,
            },
        };
        let relative = place(&parents, player_folder(&relative).as_deref(), &name)?;
        if sources.iter().any(|source| source.relative == relative) {
            return Err(io::Error::other(format!(
                "This folder holds more than one copy of the save {name}. Choose the folder of one profile."
            )));
        }
        sources.push(SourceSave {
            relative,
            origin: Origin::Container(path),
        });
    }
    if sources.is_empty() {
        return Err(io::Error::other("No complete saves were found there"));
    }
    Ok(sources)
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
    // Checks the layout and that the two profiles differ.
    plan(source, target, layout, anyway)?;
    migrate_sources(
        app,
        &profile_sources(source, layout)?,
        target,
        target_profile,
        layout,
        anyway,
    )
}

/// [`migrate`] for any list of sources, such as saves the user imports.
pub fn migrate_sources(
    app: &Path,
    sources: &[SourceSave],
    target: &Path,
    target_profile: &str,
    layout: &SaveLayout,
    anyway: bool,
) -> io::Result<Outcome> {
    let plan = plan_sources(sources, target, layout, anyway)?;
    if plan.additions == 0 {
        return Ok(Outcome {
            plan,
            backup: None,
            copied: 0,
        });
    }
    let backup = storage::backup(app, target, target_profile, REASON)?;
    let mut copied = 0;
    for (item, source) in plan.items.iter().zip(sources) {
        if item.action != Action::Add {
            continue;
        }
        let newest = source
            .origin
            .newest()?
            .filter(|version| version.number == item.from_version)
            .ok_or_else(|| io::Error::other("The source save changed during migration"))?;
        // A runtime that was never played has no save namespace yet: create
        // it from the profile root, one checked level at a time.
        let container = storage::ensure_dir(
            target,
            &Path::new(layout.namespace()).join(&source.relative),
        )?;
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

/// Containers the game writes at every start. A runtime that was only tried has
/// them too, so they say nothing about how far someone has played.
const NOT_PROGRESS: [&str; 2] = ["Player", "SettingsProfileSettings"];

fn progress(container: &Path) -> bool {
    file_name(container)
        .and_then(|name| name.split('~').next())
        .is_some_and(|slot| !NOT_PROGRESS.contains(&slot))
}

/// The container the game last saved progress in, and when.
fn last_progress(profile: &Path, layout: &SaveLayout) -> io::Result<Option<(PathBuf, i64)>> {
    let saves = saves_root(profile, layout);
    let mut last: Option<(PathBuf, i64)> = None;
    for relative in containers(&saves, MAX_DEPTH)? {
        if progress(&relative)
            && let Some(version) = versions(&saves.join(&relative))?.0
            && last
                .as_ref()
                .is_none_or(|(_, saved)| version.newest > *saved)
        {
            last = Some((relative, version.newest));
        }
    }
    Ok(last)
}

/// A save profile another one could continue from.
#[derive(Clone, Debug)]
pub struct Candidate {
    pub profile: String,
    /// The runtime that plays it.
    pub name: String,
    pub path: PathBuf,
}

/// The most recent progress, held by another profile than the one it is
/// offered to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Latest {
    pub source: String,
    pub name: String,
    /// When the game last saved there.
    pub saved: u64,
    /// When it last saved in the profile the offer is for, if it ever did.
    pub held: Option<u64>,
    /// That profile went on from another point in the same place. Taking the
    /// saves over would keep its own from loading, so the user looks first.
    pub review: bool,
}

/// Finds the profile with the most recent progress, when it is more recent
/// than the progress in `target` and [`migrate`] can bring it there. Reads only.
pub fn latest(
    candidates: &[Candidate],
    target: &Path,
    layout: &SaveLayout,
) -> io::Result<Option<Latest>> {
    check_layout(layout)?;
    let held = last_progress(target, layout)?.map(|(_, saved)| saved);
    // One unreadable profile does not hide the others.
    let newest = candidates
        .iter()
        .filter_map(|candidate| {
            let (container, saved) = last_progress(&candidate.path, layout).ok()??;
            Some((candidate, container, saved))
        })
        .max_by_key(|(_, _, saved)| *saved)
        .filter(|(_, _, saved)| held.is_none_or(|held| *saved > held));
    let Some((candidate, container, saved)) = newest else {
        return Ok(None);
    };
    let source = SourceSave {
        origin: Origin::Container(saves_root(&candidate.path, layout).join(&container)),
        relative: container,
    };
    let plan = plan_sources(&[source], target, layout, false)?;
    if plan.additions + plan.overridable == 0 {
        return Ok(None);
    }
    let seconds = |time: i64| time.max(0) as u64;
    Ok(Some(Latest {
        source: candidate.profile.clone(),
        name: candidate.name.clone(),
        saved: seconds(saved),
        held: held.map(seconds),
        review: plan.additions == 0,
    }))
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
        let container = containers(&saves, MAX_DEPTH)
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

    const PROFILE: &str = "7952987A/saves/0009000000000001/user/Player~333dc56ddffd8ea0";

    /// Writes a version as the game did at `time`.
    fn saved_at(profile: &Path, container: &str, number: u64, time: i64) {
        write_version(profile, container, number, format!("{number}").as_bytes());
        age_files(&profile.join(container).join(format!("v{number}")), time);
    }

    fn offer(target: &Path, others: &[(&str, &Path)]) -> Option<Latest> {
        let candidates = others
            .iter()
            .map(|(id, path)| Candidate {
                profile: (*id).into(),
                name: id.to_uppercase(),
                path: path.to_path_buf(),
            })
            .collect::<Vec<_>>();
        latest(&candidates, target, &layout()).unwrap()
    }

    #[test]
    fn saves_follow_from_one_runtime_to_the_other_and_back() {
        let (root, proton, _, app) = fixture();
        let native = root.path().join("native/saves");
        saved_at(&proton, CONTAINER, 79, 1_000);
        saved_at(&proton, PROFILE, 26, 900);

        // The native runtime was never started and has no save folder.
        assert_eq!(
            offer(&native, &[("proton", &proton)]),
            Some(Latest {
                source: "proton".into(),
                name: "PROTON".into(),
                saved: 1_000,
                held: None,
                review: false,
            })
        );
        assert_eq!(offer(&proton, &[("native", &native)]), None);
        assert!(!native.exists(), "looking makes nothing");
        fs::create_dir_all(&native).unwrap();
        let moved = migrate(&app, &proton, &native, "native", &layout(), false).unwrap();
        assert_eq!(moved.copied, 2);
        // Both hold the same save now, so neither side offers anything.
        assert_eq!(offer(&native, &[("proton", &proton)]), None);
        assert_eq!(offer(&proton, &[("native", &native)]), None);

        // An evening in the native runtime, then back.
        let later = i64::from(u32::MAX);
        saved_at(&native, CONTAINER, 101, later);
        let back = offer(&proton, &[("native", &native)]).unwrap();
        assert_eq!((back.held, back.review), (Some(1_000), false));
        migrate(&app, &native, &proton, "proton", &layout(), false).unwrap();
        assert_eq!(
            fs::read(proton.join(CONTAINER).join("v101/0")).unwrap(),
            b"101"
        );
        assert!(proton.join(CONTAINER).join("v79/0").is_file());
    }

    #[test]
    fn a_runtime_that_was_only_tried_has_no_progress() {
        let (_root, source, target, _app) = fixture();
        saved_at(&source, CONTAINER, 79, 1_000);
        saved_at(&source, PROFILE, 26, 1_000);
        saved_at(&target, PROFILE, 1, 2_000);
        let found = offer(&target, &[("cnf", &source)]).unwrap();
        assert_eq!((found.held, found.review), (None, false));
        // Its start is no reason to offer it to the other one either.
        assert_eq!(offer(&source, &[("tried", &target)]), None);
    }

    #[test]
    fn progress_of_its_own_is_looked_at_first_and_only_the_latest_counts() {
        let (root, source, target, _app) = fixture();
        saved_at(&source, CONTAINER, 85, 3_000);
        saved_at(&target, CONTAINER, 101, 2_000);
        assert!(offer(&target, &[("cnf", &source)]).unwrap().review);

        // A third runtime was played even later, from where the target is.
        let third = root.path().join("third");
        saved_at(&third, CONTAINER, 110, 4_000);
        let found = offer(&target, &[("cnf", &source), ("third", &third)]).unwrap();
        assert_eq!((found.source.as_str(), found.review), ("third", false));

        // The target was played last.
        saved_at(&target, CONTAINER, 102, 5_000);
        assert_eq!(offer(&target, &[("cnf", &source), ("third", &third)]), None);
    }

    #[test]
    fn nothing_is_offered_that_would_not_arrive() {
        let (_root, source, target, _app) = fixture();
        // The target holds the same bytes, only written earlier.
        saved_at(&source, CONTAINER, 4, 2_000);
        saved_at(&target, CONTAINER, 4, 1_000);
        fs::write(target.join(CONTAINER).join("v4/manifest"), "manifest 4").unwrap();
        age_files(&target.join(CONTAINER).join("v4"), 1_000);
        assert_eq!(offer(&target, &[("cnf", &source)]), None);
        // A half-written version is all there is.
        fs::remove_dir_all(target.join(CONTAINER)).unwrap();
        fs::create_dir_all(target.join(CONTAINER).join("v9.new")).unwrap();
        assert_eq!(offer(&target, &[("cnf", &source)]), None);
        assert_eq!(offer(&target, &[]), None);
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

    /// A save version as the game writes it: the manifest starts with the slot name.
    fn game_version(dir: &Path, slot: &str, data: &[u8]) {
        fs::create_dir_all(dir).unwrap();
        let mut manifest = vec![];
        for text in [slot, slot, "Save Game Data"] {
            manifest.extend((text.len() as u32).to_le_bytes());
            manifest.extend(text.as_bytes());
        }
        fs::write(dir.join("manifest"), manifest).unwrap();
        fs::write(dir.join("0"), data).unwrap();
    }

    const PLAYER: &str = "7952987A/saves/0009000000000001/user";

    #[test]
    fn the_container_name_is_found_from_a_saves_manifest() {
        let dir = tempfile::tempdir().unwrap();
        for (slot, name) in [
            ("Player", "Player~333dc56ddffd8ea0"),
            ("SARC0015", "SARC0015~f3ad35e1a05a7da0"),
            (
                "SettingsProfileSettings",
                "SettingsProfileSettings~0b4e25fca06268d0",
            ),
        ] {
            let version = dir.path().join(slot);
            game_version(&version, slot, b"x");
            assert_eq!(manifest_container(&version).unwrap(), name);
            assert!(container_name(name));
        }
        assert!(!container_name("Player") && !container_name("../x~0011223344556677"));
        fs::write(
            dir.path().join("Player/manifest"),
            b"\xff\xff\xff\xffPlayer",
        )
        .unwrap();
        assert!(manifest_container(&dir.path().join("Player")).is_err());
    }

    #[test]
    fn an_imported_profile_folder_goes_into_the_targets_player_folder() {
        let (_root, source, target, app) = fixture();
        write_version(
            &target,
            &format!("{PLAYER}/Player~333dc56ddffd8ea0"),
            2,
            b"old",
        );
        // Another computer's saves, under another user folder.
        let other = "7952987A/saves/0009000000000001/someone-else";
        write_version(
            &source,
            &format!("{other}/Player~333dc56ddffd8ea0"),
            5,
            b"new",
        );
        write_version(
            &source,
            &format!("{other}/SARC0015~f3ad35e1a05a7da0"),
            3,
            b"slot",
        );
        let sources = import_sources(&source, &target, &layout()).unwrap();
        let outcome = migrate_sources(&app, &sources, &target, "cnf", &layout(), false).unwrap();
        assert_eq!(outcome.copied, 2);
        assert!(outcome.backup.is_some(), "the target is backed up first");
        assert_eq!(
            fs::read(target.join(PLAYER).join("Player~333dc56ddffd8ea0/v5/0")).unwrap(),
            b"new"
        );
        assert_eq!(
            fs::read(target.join(PLAYER).join("Player~333dc56ddffd8ea0/v2/0")).unwrap(),
            b"old"
        );
        assert_eq!(
            fs::read(target.join(PLAYER).join("SARC0015~f3ad35e1a05a7da0/v3/0")).unwrap(),
            b"slot"
        );
        assert!(!target.join(other).exists());
    }

    #[test]
    fn one_picked_save_version_or_file_is_imported() {
        let (root, _source, target, app) = fixture();
        write_version(
            &target,
            &format!("{PLAYER}/Player~333dc56ddffd8ea0"),
            2,
            b"old",
        );
        // A version folder inside its container keeps its number.
        let container = root.path().join("shared/Player~333dc56ddffd8ea0");
        write_version(&container, "", 9, b"nine");
        write_version(&container, "", 4, b"four");
        let sources = import_sources(&container.join("v4"), &target, &layout()).unwrap();
        let plan = plan_sources(&sources, &target, &layout(), false).unwrap();
        assert_eq!((plan.additions, plan.items[0].write_version), (1, Some(4)));
        // A file inside a loose save: its slot comes from the manifest.
        let loose = root.path().join("download");
        game_version(&loose, "SARC0015", b"slot");
        let sources = import_sources(&loose.join("0"), &target, &layout()).unwrap();
        assert_eq!(
            sources[0].relative,
            Path::new("0009000000000001/user/SARC0015~f3ad35e1a05a7da0")
        );
        migrate_sources(&app, &sources, &target, "cnf", &layout(), false).unwrap();
        assert_eq!(
            fs::read(target.join(PLAYER).join("SARC0015~f3ad35e1a05a7da0/v1/0")).unwrap(),
            b"slot"
        );
        // The same save again is already there.
        let plan = plan_sources(&sources, &target, &layout(), false).unwrap();
        assert_eq!(plan.items[0].action, Action::Identical);
    }

    #[test]
    fn a_loose_save_is_ordered_by_its_write_time() {
        let (root, _source, target, app) = fixture();
        let slot = format!("{PLAYER}/Player~333dc56ddffd8ea0");
        write_version(&target, &slot, 7, b"target");
        let loose = root.path().join("loose");
        game_version(&loose, "Player", b"older");
        age_files(&loose, 3600);
        let sources = import_sources(&loose, &target, &layout()).unwrap();
        let plan = plan_sources(&sources, &target, &layout(), false).unwrap();
        assert_eq!(plan.items[0].action, Action::Skip);
        assert!(plan.items[0].overridable);
        // Used anyway, it goes above the target's own save, after a backup.
        let outcome = migrate_sources(&app, &sources, &target, "cnf", &layout(), true).unwrap();
        assert_eq!(outcome.copied, 1);
        assert_eq!(fs::read(target.join(&slot).join("v8/0")).unwrap(), b"older");
        assert_eq!(
            fs::read(target.join(&slot).join("v7/0")).unwrap(),
            b"target"
        );
    }

    #[test]
    fn imports_that_cannot_be_placed_safely_are_refused() {
        let (root, source, target, _app) = fixture();
        let loose = root.path().join("loose");
        game_version(&loose, "Player", b"x");
        // No player folder in the target yet, and none in a loose save.
        let error = import_sources(&loose, &target, &layout()).unwrap_err();
        assert!(
            error.to_string().contains("Play this runtime once"),
            "{error}"
        );
        // A profile folder brings its own player folder along.
        write_version(
            &source,
            &format!("{PLAYER}/Player~333dc56ddffd8ea0"),
            1,
            b"x",
        );
        assert_eq!(
            import_sources(&source, &target, &layout()).unwrap()[0].relative,
            Path::new("0009000000000001/user/Player~333dc56ddffd8ea0")
        );
        // The target's own saves, or a folder holding them.
        write_version(
            &target,
            &format!("{PLAYER}/Player~333dc56ddffd8ea0"),
            1,
            b"x",
        );
        assert!(import_sources(&target.join(PLAYER), &target, &layout()).is_err());
        assert!(import_sources(root.path(), &target, &layout()).is_err());
        // Two profiles' copies of one save cannot both go into the same place.
        let both = root.path().join("both");
        write_version(
            &both,
            "a/7952987A/saves/t/u/Player~333dc56ddffd8ea0",
            1,
            b"a",
        );
        write_version(
            &both,
            "b/7952987A/saves/t/u/Player~333dc56ddffd8ea0",
            2,
            b"b",
        );
        let error = import_sources(&both, &target, &layout()).unwrap_err();
        assert!(error.to_string().contains("more than one copy"), "{error}");
        // A folder without saves.
        fs::create_dir_all(root.path().join("empty")).unwrap();
        assert!(import_sources(&root.path().join("empty"), &target, &layout()).is_err());
    }
}

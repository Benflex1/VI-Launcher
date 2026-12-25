//! What the folder with the game looks like, and where it is (roadmap X09).
//!
//! The first run looks for it before the user is asked. Only names are read,
//! on local disks; nothing is opened or changed.

use crate::adapters::Adapter;
use crate::cancel::CancelToken;
use crate::layout;
use std::collections::{BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

pub const PROGRAM: &str = "game_scarlett_master.exe";
const SHADERS: &str = "shaders.rpf";
/// Where the launch scripts look for the program, below the chosen folder.
const PLACES: [&str; 4] = ["", "game", "GTA6-Build", "GTA6-Build/game"];

/// How far below a home folder or a disk the game may be.
const DEPTH: usize = 5;
/// Folders read on one disk. A home folder has a few thousand at this depth.
const FOLDERS: usize = 100_000;
/// Copies of the game worth offering.
const COPIES: usize = 8;

/// File systems on disks of this computer. A network drive that is away would
/// hold up the search, and memory holds no game.
const LOCAL: [&str; 15] = [
    "bcachefs", "btrfs", "exfat", "ext2", "ext3", "ext4", "f2fs", "fuseblk", "hfsplus", "jfs",
    "ntfs", "ntfs3", "vfat", "xfs", "zfs",
];
/// Folders of the system below `/`.
const SYSTEM: [&str; 21] = [
    "bin",
    "boot",
    "dev",
    "efi",
    "etc",
    "home",
    "lib",
    "lib32",
    "lib64",
    "libx32",
    "lost+found",
    "nix",
    "proc",
    "root",
    "run",
    "sbin",
    "snap",
    "sys",
    "tmp",
    "usr",
    "var",
];

/// Whether a launch script finds the game in this folder.
pub fn inside(folder: &Path) -> bool {
    PLACES
        .iter()
        .any(|place| folder.join(place).join(PROGRAM).is_file())
}

/// The folder to use as the game folder when the user, or the search, points
/// at `folder`. That is the one the bundled runtimes expect if it is there,
/// otherwise the nearest one that holds the game itself.
pub fn directory(folder: &Path, templates: &[Adapter]) -> Option<PathBuf> {
    layout::game_directory(folder, templates).or_else(|| {
        std::fs::canonicalize(folder)
            .ok()?
            .ancestors()
            .take(layout::ANCESTOR_LIMIT + 1)
            .find(|folder| inside(folder))
            .map(Path::to_path_buf)
    })
}

/// The folders that hold a copy of the game, those in the home folder first.
/// Every disk has its own thread, so that one that sleeps or hangs costs no
/// more than `wait`.
pub fn search(home: &Path, wait: Duration) -> Vec<PathBuf> {
    let table = std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
    let (places, mounts) = places(home, Path::new("/"), &table);
    look(places, wait, move |place, cancel, found| {
        walk(place, &mounts, cancel, found);
    })
}

fn look(
    places: Vec<PathBuf>,
    wait: Duration,
    walk: impl Fn(&Path, &CancelToken, &dyn Fn(PathBuf)) + Send + Sync + 'static,
) -> Vec<PathBuf> {
    let end = Instant::now() + wait;
    let cancel = CancelToken::new();
    let walk = Arc::new(walk);
    let (sender, receiver) = mpsc::channel();
    for (order, place) in places.into_iter().enumerate() {
        let (sender, walk, cancel) = (sender.clone(), walk.clone(), cancel.clone());
        // Without a thread this disk is not searched.
        let _ = std::thread::Builder::new()
            .name("vi-find-game".into())
            .spawn(move || {
                walk(&place, &cancel, &|found| {
                    let _ = sender.send((order, found));
                });
            });
    }
    drop(sender);
    let mut found = vec![];
    while found.len() < COPIES
        && let Ok(copy) = receiver.recv_timeout(end.saturating_duration_since(Instant::now()))
    {
        found.push(copy);
    }
    cancel.cancel();
    // Each place reports its nearest copy first.
    found.sort_by_key(|(order, _)| *order);
    let mut seen = BTreeSet::new();
    found
        .into_iter()
        .map(|(_, folder)| folder)
        .filter(|folder| {
            seen.insert(std::fs::canonicalize(folder).unwrap_or_else(|_| folder.clone()))
        })
        .collect()
}

/// Reads folder by folder, the nearest first.
fn walk(place: &Path, mounts: &BTreeSet<PathBuf>, cancel: &CancelToken, found: &dyn Fn(PathBuf)) {
    let mut next = VecDeque::from([(place.to_path_buf(), 0)]);
    let mut left = FOLDERS;
    while let Some((folder, depth)) = next.pop_front() {
        if left == 0 || cancel.is_cancelled() {
            return;
        }
        left -= 1;
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        let mut below = vec![];
        let mut files = 0;
        for entry in entries.flatten() {
            let name = entry.file_name();
            if name == PROGRAM || name == SHADERS {
                files += usize::from(entry.path().is_file());
            } else if depth < DEPTH
                && !name.as_encoded_bytes().starts_with(b".")
                && name != "node_modules"
                && entry.file_type().is_ok_and(|kind| kind.is_dir())
                && !mounts.contains(&entry.path())
            {
                below.push((entry.path(), depth + 1));
            }
        }
        if files == 2 {
            found(folder);
            continue;
        }
        below.sort();
        next.extend(below);
    }
}

/// Where to look, and every mount point, which is either one of these places
/// or not looked at.
fn places(home: &Path, root: &Path, table: &str) -> (Vec<PathBuf>, BTreeSet<PathBuf>) {
    let mut mounts = BTreeSet::new();
    let mut places = vec![home.to_path_buf()];
    // Folders the user made beside those of the system, such as /games.
    if let Ok(entries) = std::fs::read_dir(root) {
        let mut own: Vec<PathBuf> = entries
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
            .filter(|entry| {
                let name = entry.file_name();
                !name.as_encoded_bytes().starts_with(b".")
                    && !SYSTEM.iter().any(|system| name == *system)
            })
            .map(|entry| entry.path())
            .collect();
        own.sort();
        places.extend(own);
    }
    for (point, kind) in table.lines().filter_map(mount) {
        let below = point.strip_prefix(root).unwrap_or(&point);
        let system = below
            .components()
            .next()
            .is_none_or(|first| SYSTEM.iter().any(|name| first.as_os_str() == *name))
            && !below.starts_with("run/media");
        // A disk of the user can also be mounted in the home folder.
        let own = !system || point.starts_with(home) && point != home;
        if own && LOCAL.contains(&kind) && !places.contains(&point) {
            places.push(point.clone());
        } else if !LOCAL.contains(&kind) {
            places.retain(|place| place == home || *place != point);
        }
        mounts.insert(point);
    }
    (places, mounts)
}

/// The mount point and the file system of a line of `/proc/self/mountinfo`.
fn mount(line: &str) -> Option<(PathBuf, &str)> {
    let (before, after) = line.split_once(" - ")?;
    let point = before.split(' ').nth(4)?;
    Some((unescaped(point), after.split(' ').next()?))
}

/// The kernel writes a space, a tab, a line break and `\` as `\` and three
/// octal digits.
fn unescaped(text: &str) -> PathBuf {
    use std::os::unix::ffi::OsStringExt;
    let mut bytes = vec![];
    let mut rest = text.as_bytes();
    while let Some((&first, after)) = rest.split_first() {
        let code = (first == b'\\')
            .then(|| after.get(..3))
            .flatten()
            .and_then(|digits| std::str::from_utf8(digits).ok())
            .and_then(|digits| u8::from_str_radix(digits, 8).ok());
        bytes.push(code.unwrap_or(first));
        rest = if code.is_some() { &after[3..] } else { after };
    }
    PathBuf::from(std::ffi::OsString::from_vec(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn game(folder: &Path) -> PathBuf {
        fs::create_dir_all(folder).unwrap();
        for file in [PROGRAM, SHADERS] {
            fs::write(folder.join(file), b"").unwrap();
        }
        folder.to_path_buf()
    }

    #[test]
    fn copies_of_the_game_are_found_wherever_the_user_keeps_games() {
        let temp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(temp.path()).unwrap();
        let home = root.join("home/player");
        let near = game(&home.join("Games/GTA6-Build"));
        let deep = game(&home.join("Documents/a/b/c/VI"));
        let own = game(&root.join("games/VI"));
        let disk = game(&root.join("run/media/player/My Disk/VI"));
        let inner = game(&home.join("disk/VI"));
        let link = home.join("Games/link");
        std::os::unix::fs::symlink(&own, &link).unwrap();
        // None of these is offered.
        game(&home.join(".local/share/Trash/files/VI"));
        game(&home.join("1/2/3/4/5/6"));
        game(&root.join("usr/VI"));
        game(&root.join("mnt/nas/VI"));
        game(&near.join("backup"));
        fs::create_dir_all(home.join("Downloads")).unwrap();
        fs::write(home.join("Downloads").join(PROGRAM), b"").unwrap();
        fs::create_dir_all(home.join("Odd").join(PROGRAM)).unwrap();
        fs::write(home.join("Odd").join(SHADERS), b"").unwrap();

        let at = |path: &str| root.join(path).display().to_string().replace(' ', "\\040");
        let table = [
            ("", "ext4"),
            ("home", "btrfs"),
            ("usr", "ext4"),
            ("run/media/player/My Disk", "ntfs3"),
            ("home/player/disk", "ext4"),
            ("mnt/nas", "nfs4"),
            ("home/player/cloud", "fuse.rclone"),
        ]
        .map(|(point, kind)| {
            let point = at(point);
            let point = point.trim_end_matches('/');
            format!("36 35 98:0 / {point} rw,noatime master:1 - {kind} /dev/x rw")
        })
        .join("\n");
        game(&home.join("cloud/VI"));
        let (places, mounts) = places(&home, &root, &table);
        let found = look(
            places,
            Duration::from_secs(20),
            move |place, cancel, found| {
                walk(place, &mounts, cancel, found);
            },
        );
        assert_eq!(found[..2], [near, deep]);
        let rest: BTreeSet<_> = found[2..].iter().cloned().collect();
        assert_eq!(rest, [own, disk, inner].into());
    }

    #[test]
    fn a_disk_that_does_not_answer_holds_up_nothing_but_itself() {
        let (hung, answers) = mpsc::channel::<()>();
        let answers = std::sync::Mutex::new(answers);
        let started = Instant::now();
        let found = look(
            vec!["/hangs".into(), "/works".into()],
            Duration::from_millis(300),
            move |place, _, found| {
                if place == Path::new("/hangs") {
                    let _ = answers.lock().unwrap().recv();
                }
                found(place.join("VI"));
            },
        );
        assert_eq!(found, [PathBuf::from("/works/VI")]);
        assert!(started.elapsed() < Duration::from_secs(10));
        drop(hung);
    }

    #[test]
    fn the_game_folder_is_the_one_every_runtime_can_use() {
        let temp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(temp.path()).unwrap();
        let templates = crate::adapters::roster(false);
        // The bundled runtimes want the folder above GTA6-Build.
        let build = game(&root.join("Games/GTA6-Build"));
        assert_eq!(directory(&build, &templates), Some(root.join("Games")));
        assert!(inside(&root.join("Games")) && inside(&build));
        let other = game(&root.join("Other/VI"));
        fs::create_dir_all(other.join("data/x")).unwrap();
        assert_eq!(directory(&other, &templates), Some(other.clone()));
        assert_eq!(directory(&other.join("data/x"), &templates), Some(other));
        assert_eq!(directory(&root.join("Other"), &templates), None);
        assert!(!inside(&root.join("Other")));
        assert_eq!(directory(&root.join("gone"), &templates), None);
    }

    #[test]
    #[ignore = "looks at the disks of this computer"]
    fn the_real_disks_are_searched_quickly() {
        let started = Instant::now();
        let home = PathBuf::from(std::env::var_os("HOME").unwrap());
        let found = search(&home, Duration::from_secs(5));
        println!("{} copies in {:?}", found.len(), started.elapsed());
        assert!(started.elapsed() < Duration::from_secs(6));
    }
}

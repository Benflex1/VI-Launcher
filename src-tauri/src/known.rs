//! Digests of files that did not change since they were last read.
//!
//! A runtime's program and a large mod have hundreds of megabytes, and the
//! launcher shows and compares their digests again and again, also right after
//! it started. So it remembers each digest together with what the file system
//! says about the file, and reads the file again only when that changed.
//!
//! This never decides alone what runs: the program and the mods of a session
//! are read in full right before it starts ([`crate::session::Active::spawn`]).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, Metadata};
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// In the launcher's data folder.
pub const FILE: &str = "known-digests.json";

/// Anything smaller is read faster than it is looked up and written down.
const WORTH_IT: u64 = 1024 * 1024;

/// Another write right after the last one may not show in a file's times.
const SETTLED: i64 = 2;

static KNOWN: Mutex<Known> = Mutex::new(Known::new());

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Entry {
    stamp: String,
    digest: String,
}

/// What tells one content from another without reading it.
#[derive(Debug, PartialEq, Eq)]
struct Stamp {
    text: String,
    size: u64,
    /// When the newest part of it changed, in seconds.
    changed: i64,
}

#[derive(Debug)]
struct Known {
    entries: BTreeMap<String, Entry>,
    /// Where they are kept between two starts of the launcher.
    file: Option<PathBuf>,
    unsaved: bool,
}

impl Known {
    const fn new() -> Self {
        Self {
            entries: BTreeMap::new(),
            file: None,
            unsaved: false,
        }
    }
}

/// The SHA-256 of a file, as [`crate::adapters::hash_file`] gives it.
pub fn file(path: &Path) -> io::Result<String> {
    let now = crate::storage::now();
    digest(&KNOWN, path, now, stamp_file, crate::adapters::hash_file)
}

/// The digest of a folder, as [`crate::storage::tree_digest`] gives it.
pub fn tree(path: &Path) -> io::Result<String> {
    let now = crate::storage::now();
    digest(&KNOWN, path, now, stamp_tree, crate::storage::tree_digest)
}

/// Remembers what an earlier launcher wrote to `file`, and keeps it there from
/// now on. Without a readable file every digest is taken again.
pub fn open(file: PathBuf) {
    let entries = crate::storage::json(&file).unwrap_or_default();
    let mut known = lock(&KNOWN);
    known.entries = entries;
    known.file = Some(file);
}

/// Writes what is new since the last call. Called every second, so many files
/// are one write.
pub fn save() {
    save_in(&KNOWN);
}

fn lock(known: &Mutex<Known>) -> MutexGuard<'_, Known> {
    known.lock().unwrap_or_else(PoisonError::into_inner)
}

fn save_in(known: &Mutex<Known>) {
    let (file, entries) = {
        let mut known = lock(known);
        let Some(file) = known.file.clone().filter(|_| known.unsaved) else {
            return;
        };
        known.unsaved = false;
        let there = |path: &String| fs::symlink_metadata(path).is_ok();
        known.entries.retain(|path, _| there(path));
        (file, known.entries.clone())
    };
    // The next start reads the files again, that is all.
    let _ = crate::storage::write_json(&file, &entries);
}

fn digest(
    known: &Mutex<Known>,
    path: &Path,
    now: u64,
    stamp: impl Fn(&Path) -> io::Result<Stamp>,
    read: impl FnOnce(&Path) -> io::Result<String>,
) -> io::Result<String> {
    // What cannot be stamped, such as a link, is for `read` to refuse.
    let (Some(name), Ok(before)) = (path.to_str(), stamp(path)) else {
        return read(path);
    };
    if before.size < WORTH_IT {
        return read(path);
    }
    if let Some(entry) = lock(known).entries.get(name)
        && entry.stamp == before.text
    {
        return Ok(entry.digest.clone());
    }
    let digest = read(path)?;
    let settled = now as i64 > before.changed + SETTLED;
    if settled && stamp(path).is_ok_and(|after| after == before) {
        let mut known = lock(known);
        known.entries.insert(
            name.to_owned(),
            Entry {
                stamp: before.text,
                digest: digest.clone(),
            },
        );
        known.unsaved = true;
    }
    Ok(digest)
}

/// The change time is set by the kernel alone, so a file written with its old
/// size and its old times still differs. The device number is left out: it may
/// change with every start of the computer.
fn describe(meta: &Metadata) -> String {
    format!(
        "{} {} {}.{} {}.{}",
        meta.ino(),
        meta.len(),
        meta.mtime(),
        meta.mtime_nsec(),
        meta.ctime(),
        meta.ctime_nsec()
    )
}

fn stamp_file(path: &Path) -> io::Result<Stamp> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() {
        return Err(io::Error::other("Not a regular file"));
    }
    Ok(Stamp {
        text: format!("file {}", describe(&meta)),
        size: meta.len(),
        changed: meta.ctime(),
    })
}

/// Every file with its path, and every folder by its path.
fn stamp_tree(root: &Path) -> io::Result<Stamp> {
    use sha2::{Digest, Sha256};
    fn add(folder: &Path, hash: &mut Sha256, stamp: &mut Stamp, depth: u8) -> io::Result<()> {
        if depth > 24 || !fs::symlink_metadata(folder)?.is_dir() {
            return Err(io::Error::other("Not a plain folder"));
        }
        let mut entries = fs::read_dir(folder)?.collect::<io::Result<Vec<_>>>()?;
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let name = entry.file_name();
            hash.update((name.len() as u64).to_le_bytes());
            hash.update(name.as_encoded_bytes());
            if entry.file_type()?.is_dir() {
                hash.update([0]);
                add(&entry.path(), hash, stamp, depth + 1)?;
            } else {
                let file = stamp_file(&entry.path())?;
                hash.update([1]);
                hash.update(file.text.as_bytes());
                stamp.size += file.size;
                stamp.changed = stamp.changed.max(file.changed);
            }
        }
        hash.update([255]);
        Ok(())
    }
    let mut hash = Sha256::new();
    let mut stamp = Stamp {
        text: String::new(),
        size: 0,
        changed: 0,
    };
    add(root, &mut hash, &mut stamp, 0)?;
    stamp.text = format!("tree {:x}", hash.finalize());
    Ok(stamp)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// Long after everything the tests write.
    const LATER: u64 = 1 << 40;

    fn big(content: u8) -> Vec<u8> {
        vec![content; WORTH_IT as usize]
    }

    /// Counts how often a digest needed the file.
    struct Reads {
        known: Mutex<Known>,
        count: Cell<usize>,
    }

    impl Reads {
        fn new() -> Self {
            Self {
                known: Mutex::new(Known::new()),
                count: Cell::new(0),
            }
        }

        fn file(&self, path: &Path, now: u64) -> String {
            digest(&self.known, path, now, stamp_file, |path| {
                self.count.set(self.count.get() + 1);
                crate::adapters::hash_file(path)
            })
            .unwrap()
        }

        fn tree(&self, path: &Path) -> String {
            digest(&self.known, path, LATER, stamp_tree, |path| {
                self.count.set(self.count.get() + 1);
                crate::storage::tree_digest(path)
            })
            .unwrap()
        }
    }

    #[test]
    fn an_unchanged_file_is_read_once() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("game.exe");
        let reads = Reads::new();
        for (content, expected) in [(1, 1), (2, 2)] {
            // The same length, and possibly the same time.
            fs::write(&path, big(content)).unwrap();
            for _ in 0..3 {
                let shown = reads.file(&path, LATER);
                assert_eq!(shown, crate::adapters::hash_file(&path).unwrap());
            }
            assert_eq!(reads.count.get(), expected);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        fs::remove_file(&path).unwrap();
        assert!(file(&path).is_err());
    }

    #[test]
    fn a_file_that_was_just_written_and_a_small_one_are_always_read() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("game.exe");
        let reads = Reads::new();
        fs::write(&path, big(1)).unwrap();
        reads.file(&path, crate::storage::now());
        reads.file(&path, crate::storage::now());
        assert_eq!(reads.count.get(), 2);
        fs::write(&path, b"small").unwrap();
        reads.file(&path, LATER);
        reads.file(&path, LATER);
        assert_eq!(reads.count.get(), 4);
    }

    #[test]
    fn a_folder_is_read_again_after_any_change_in_it() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("mods");
        fs::create_dir_all(folder.join("overlay")).unwrap();
        fs::write(folder.join("overlay/overlay.asi"), big(1)).unwrap();
        fs::write(folder.join("overlay/config.ini"), b"a").unwrap();
        let reads = Reads::new();
        let mut last = reads.tree(&folder);
        assert_eq!(reads.tree(&folder), last);
        assert_eq!(reads.count.get(), 1);
        type Change = (&'static str, fn(&Path) -> io::Result<()>);
        let changes: [Change; 5] = [
            ("a small file", |f| {
                fs::write(f.join("overlay/config.ini"), b"b")
            }),
            ("a new file", |f| fs::write(f.join("new.asi"), b"new")),
            ("another name", |f| {
                fs::rename(f.join("new.asi"), f.join("old.asi"))
            }),
            ("a new folder", |f| fs::create_dir(f.join("empty"))),
            ("a removed file", |f| fs::remove_file(f.join("old.asi"))),
        ];
        for (count, (what, change)) in changes.into_iter().enumerate() {
            change(&folder).unwrap();
            let now = reads.tree(&folder);
            assert_ne!(now, last, "{what}");
            assert_eq!(now, crate::storage::tree_digest(&folder).unwrap());
            assert_eq!(reads.count.get(), count + 2, "{what}");
            last = now;
        }
        // A link is refused, not followed.
        std::os::unix::fs::symlink("/etc/hostname", folder.join("link")).unwrap();
        assert!(tree(&folder).is_err());
    }

    #[test]
    fn digests_are_kept_between_two_starts_while_their_files_exist() {
        let root = tempfile::tempdir().unwrap();
        let kept = root.path().join(FILE);
        let (stays, goes) = (root.path().join("stays"), root.path().join("goes"));
        let reads = Reads::new();
        lock(&reads.known).file = Some(kept.clone());
        for path in [&stays, &goes] {
            fs::write(path, big(1)).unwrap();
            reads.file(path, LATER);
        }
        fs::remove_file(&goes).unwrap();
        save_in(&reads.known);

        let next = Reads::new();
        lock(&next.known).entries = crate::storage::json(&kept).unwrap();
        assert_eq!(lock(&next.known).entries.len(), 1);
        assert_eq!(
            next.file(&stays, LATER),
            crate::adapters::hash_file(&stays).unwrap()
        );
        assert_eq!(next.count.get(), 0);
        // Nothing new, nothing written.
        fs::remove_file(&kept).unwrap();
        save_in(&reads.known);
        assert!(!kept.exists());
    }
}

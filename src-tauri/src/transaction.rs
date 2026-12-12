//! Shared filesystem transactions for runtime lifecycle (C02/C03) and mod
//! deployment (M05).
//!
//! A [`Transaction`] makes a set of renames recoverable:
//!
//! - [`Transaction::place`] moves a staged file or tree to a new path without
//!   replacing anything (`RENAME_NOREPLACE`).
//! - [`Transaction::replace`] first moves the existing target aside into the
//!   transaction's private directory, then places the new content.
//! - [`Transaction::remove`] moves a target aside.
//!
//! Every step is written to `journal.json` *before* it runs. A step records
//! the device and inode of the object it moves; renames keep inodes, so
//! recovery can tell an object this transaction moved from one somebody else
//! created at the same path, and never deletes the latter.
//!
//! [`Transaction::commit`] marks the journal committed and then discards the
//! preserved originals. A transaction that is dropped, fails or is
//! interrupted by a crash is rolled **back** — by [`Transaction::rollback`],
//! by `Drop`, or by [`TransactionStore::recover`] on the next start. A
//! committed journal is only cleaned up. Unreadable journals are left in place
//! and reported; recovery never guesses.
//!
//! All paths must be on the same filesystem as the store (rename semantics).
//! Callers hold `Engine::exclusive()` for the whole transaction.

use crate::contract::InstallationId;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

pub const JOURNAL_VERSION: u32 = 1;
const JOURNAL: &str = "journal.json";
const SAVED: &str = "saved";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    Open,
    Committed,
}

/// Identity of a filesystem object, preserved by rename.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Identity {
    pub dev: u64,
    pub ino: u64,
}

impl Identity {
    fn of(path: &Path) -> io::Result<Self> {
        let metadata = fs::symlink_metadata(path)?;
        Ok(Self {
            dev: metadata.dev(),
            ino: metadata.ino(),
        })
    }

    fn at(path: &Path) -> Option<Self> {
        Self::of(path).ok()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "step")]
pub enum Step {
    /// `object` was (or is about to be) renamed to `target`.
    Placed { target: PathBuf, object: Identity },
    /// The original at `target` was (or is about to be) moved to `saved`
    /// (relative to the transaction directory).
    Preserved {
        target: PathBuf,
        saved: String,
        object: Identity,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Journal {
    pub version: u32,
    pub kind: String,
    pub installation: Option<InstallationId>,
    pub created: u64,
    pub state: State,
    pub steps: Vec<Step>,
}

#[cfg(test)]
thread_local! {
    /// Test-only fault injection: return an error at the named checkpoint.
    /// Checkpoints: `intent`, `rename`, `commit`.
    pub(crate) static FAIL_AT: std::cell::Cell<Option<&'static str>> =
        const { std::cell::Cell::new(None) };
}

fn checkpoint(_name: &'static str) -> io::Result<()> {
    #[cfg(test)]
    if FAIL_AT.with(|point| point.get() == Some(_name)) {
        return Err(io::Error::other(format!("injected failure at {_name}")));
    }
    Ok(())
}

/// A private directory that holds one sub-directory per transaction.
#[derive(Clone, Debug)]
pub struct TransactionStore {
    root: PathBuf,
}

/// What startup recovery did with one transaction directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Recovered {
    RolledBack {
        kind: String,
        steps: usize,
    },
    Finished {
        kind: String,
    },
    /// The journal could not be read; the directory was left untouched.
    Unreadable {
        path: PathBuf,
        reason: String,
    },
}

impl TransactionStore {
    pub fn new(root: &Path) -> io::Result<Self> {
        crate::storage::private_dir(root)?;
        Ok(Self {
            root: root.to_path_buf(),
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Starts a transaction. `kind` is a short ASCII label (e.g.
    /// `runtime-install`, `mod-deploy`).
    pub fn begin(
        &self,
        kind: &str,
        installation: Option<&InstallationId>,
    ) -> io::Result<Transaction> {
        if !crate::storage::id(kind) {
            return Err(io::Error::other("Invalid transaction kind"));
        }
        let area = crate::staging::StagingArea::new(&self.root)?;
        let dir = area.create(kind)?;
        let path = dir.path().to_path_buf();
        // The transaction owns the directory from here on; recovery, not the
        // staging drop guard, decides its fate.
        std::mem::forget(dir);
        fs::create_dir(path.join(SAVED))?;
        let journal = Journal {
            version: JOURNAL_VERSION,
            kind: kind.to_owned(),
            installation: installation.cloned(),
            created: crate::storage::now(),
            state: State::Open,
            steps: Vec::new(),
        };
        crate::storage::write_json(&path.join(JOURNAL), &journal)?;
        Ok(Transaction {
            dir: path,
            journal,
            finished: false,
        })
    }

    /// Rolls back every unfinished transaction and removes committed ones.
    /// Run once at startup, under the operation lease, before any document
    /// that a transaction may have touched is read.
    pub fn recover(&self) -> Vec<Recovered> {
        let Ok(entries) = fs::read_dir(&self.root) else {
            return Vec::new();
        };
        let mut paths: Vec<PathBuf> = entries
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
            .map(|entry| entry.path())
            .collect();
        paths.sort();
        let mut report = Vec::new();
        let own = std::process::id();
        for dir in paths {
            let name = dir
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            if name.starts_with(".trash-") {
                let _ = crate::staging::remove_tree(&dir);
                continue;
            }
            // A transaction of another live launcher process is not ours.
            let owner = name
                .strip_prefix("op-")
                .and_then(|rest| rest.split('-').next())
                .and_then(|pid| pid.parse::<u32>().ok());
            if owner.is_some_and(|pid| pid != own && crate::staging::pid_alive(pid as i32)) {
                continue;
            }
            let journal = match crate::storage::json::<Journal>(&dir.join(JOURNAL)) {
                Ok(journal) if journal.version <= JOURNAL_VERSION => journal,
                Ok(journal) => {
                    report.push(Recovered::Unreadable {
                        reason: format!("journal version {} is newer", journal.version),
                        path: dir,
                    });
                    continue;
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    // Crashed before the first journal write: nothing moved.
                    let _ = crate::staging::remove_tree(&dir);
                    continue;
                }
                Err(error) => {
                    report.push(Recovered::Unreadable {
                        reason: error.to_string(),
                        path: dir,
                    });
                    continue;
                }
            };
            let mut tx = Transaction {
                dir,
                journal,
                finished: false,
            };
            let kind = tx.journal.kind.clone();
            if tx.journal.state == State::Committed {
                if tx.cleanup().is_ok() {
                    report.push(Recovered::Finished { kind });
                }
            } else {
                let steps = tx.journal.steps.len();
                match tx.undo() {
                    Ok(()) => report.push(Recovered::RolledBack { kind, steps }),
                    Err(error) => report.push(Recovered::Unreadable {
                        path: tx.dir.clone(),
                        reason: format!("rollback failed: {error}"),
                    }),
                }
            }
            tx.finished = true;
        }
        report
    }
}

/// An open transaction. Rolled back on drop unless committed.
#[derive(Debug)]
pub struct Transaction {
    dir: PathBuf,
    journal: Journal,
    finished: bool,
}

impl Transaction {
    /// The transaction's private directory, on the store's filesystem. Callers
    /// may stage content below `dir()/stage` so placement is a rename.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn journal(&self) -> &Journal {
        &self.journal
    }

    fn record(&mut self, step: Step) -> io::Result<()> {
        self.journal.steps.push(step);
        if let Err(error) = crate::storage::write_json(&self.dir.join(JOURNAL), &self.journal) {
            self.journal.steps.pop();
            return Err(error);
        }
        Ok(())
    }

    /// Moves `source` to `target`, which must not exist.
    pub fn place(&mut self, source: &Path, target: &Path) -> io::Result<()> {
        let object = Identity::of(source)?;
        self.record(Step::Placed {
            target: target.to_path_buf(),
            object,
        })?;
        checkpoint("intent")?;
        crate::staging::move_noreplace(source, target)?;
        checkpoint("rename")?;
        if let Some(parent) = target.parent() {
            crate::staging::fsync_dir(parent)?;
        }
        Ok(())
    }

    /// Moves the existing `target` aside, then places `source` there.
    pub fn replace(&mut self, source: &Path, target: &Path) -> io::Result<()> {
        self.remove(target)?;
        self.place(source, target)
    }

    /// Moves the existing `target` aside. It is restored on rollback and
    /// discarded on commit.
    pub fn remove(&mut self, target: &Path) -> io::Result<()> {
        let object = Identity::of(target)?;
        let saved = format!("{SAVED}/{}", self.journal.steps.len());
        self.record(Step::Preserved {
            target: target.to_path_buf(),
            saved: saved.clone(),
            object,
        })?;
        checkpoint("intent")?;
        crate::staging::move_noreplace(target, &self.dir.join(&saved))?;
        checkpoint("rename")?;
        Ok(())
    }

    /// Marks the transaction committed, then discards preserved originals.
    pub fn commit(mut self) -> io::Result<()> {
        checkpoint("commit")?;
        self.journal.state = State::Committed;
        crate::storage::write_json(&self.dir.join(JOURNAL), &self.journal)?;
        self.finished = true;
        self.cleanup()
    }

    /// Restores the state before the transaction.
    pub fn rollback(mut self) -> io::Result<()> {
        self.finished = true;
        self.undo()
    }

    fn undo(&mut self) -> io::Result<()> {
        for step in self.journal.steps.clone().into_iter().rev() {
            match step {
                Step::Placed { target, object } => {
                    // Only remove the object this transaction moved there.
                    if Identity::at(&target) == Some(object) {
                        let discard = self.dir.join(format!("discard-{}", object.ino));
                        crate::staging::move_noreplace(&target, &discard)?;
                    }
                }
                Step::Preserved {
                    target,
                    saved,
                    object,
                } => {
                    let saved = self.dir.join(saved);
                    if Identity::at(&saved) == Some(object) {
                        crate::staging::move_noreplace(&saved, &target)?;
                    }
                }
            }
        }
        self.cleanup()
    }

    fn cleanup(&mut self) -> io::Result<()> {
        // Rename first so a crash mid-delete cannot leave a half-deleted
        // journal directory that recovery would misread.
        let trash = self.dir.with_file_name(format!(
            ".trash-{}",
            self.dir.file_name().unwrap_or_default().to_string_lossy()
        ));
        fs::rename(&self.dir, &trash)?;
        crate::staging::remove_tree(&trash)
    }
}

impl Drop for Transaction {
    fn drop(&mut self) {
        if !self.finished {
            let _ = self.undo();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture {
        _temp: tempfile::TempDir,
        store: TransactionStore,
        live: PathBuf,
    }

    fn fixture() -> Fixture {
        let temp = tempfile::tempdir().unwrap();
        let store = TransactionStore::new(&temp.path().join("transactions")).unwrap();
        let live = temp.path().join("live");
        fs::create_dir(&live).unwrap();
        fs::write(live.join("original"), b"v1").unwrap();
        Fixture {
            _temp: temp,
            store,
            live,
        }
    }

    fn staged(tx: &Transaction, name: &str, body: &[u8]) -> PathBuf {
        let path = tx.dir().join(name);
        fs::write(&path, body).unwrap();
        path
    }

    fn installation() -> InstallationId {
        InstallationId::parse("cnf-v124-amd.0123456789abcdef").unwrap()
    }

    #[test]
    fn commit_applies_and_discards_originals() {
        let f = fixture();
        let mut tx = f
            .store
            .begin("runtime-repair", Some(&installation()))
            .unwrap();
        assert_eq!(tx.journal().installation, Some(installation()));
        let new = staged(&tx, "new", b"v2");
        tx.replace(&new, &f.live.join("original")).unwrap();
        let added = staged(&tx, "added", b"a");
        tx.place(&added, &f.live.join("added")).unwrap();
        tx.commit().unwrap();
        assert_eq!(fs::read(f.live.join("original")).unwrap(), b"v2");
        assert_eq!(fs::read(f.live.join("added")).unwrap(), b"a");
        assert_eq!(fs::read_dir(f.store.root()).unwrap().count(), 0);
    }

    #[test]
    fn rollback_and_drop_restore_the_previous_state() {
        let f = fixture();
        let mut tx = f.store.begin("mod-deploy", None).unwrap();
        let new = staged(&tx, "new", b"v2");
        tx.replace(&new, &f.live.join("original")).unwrap();
        tx.rollback().unwrap();
        assert_eq!(fs::read(f.live.join("original")).unwrap(), b"v1");

        let mut tx = f.store.begin("mod-deploy", None).unwrap();
        let added = staged(&tx, "added", b"a");
        tx.place(&added, &f.live.join("added")).unwrap();
        drop(tx);
        assert!(!f.live.join("added").exists());
        assert_eq!(fs::read_dir(f.store.root()).unwrap().count(), 0);
    }

    #[test]
    fn place_never_replaces_and_failed_steps_leave_state_intact() {
        let f = fixture();
        let mut tx = f.store.begin("runtime-install", None).unwrap();
        let new = staged(&tx, "new", b"v2");
        let error = tx.place(&new, &f.live.join("original")).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        tx.rollback().unwrap();
        // Recovery must not delete a pre-existing object at a Placed target.
        assert_eq!(fs::read(f.live.join("original")).unwrap(), b"v1");
    }

    /// Simulates a crash at each checkpoint (the transaction is leaked, not
    /// dropped) and checks that startup recovery restores the original state.
    #[test]
    fn recovery_rolls_back_a_crash_at_every_checkpoint() {
        for point in ["intent", "rename"] {
            let f = fixture();
            let mut tx = f.store.begin("runtime-repair", None).unwrap();
            let new = staged(&tx, "new", b"v2");
            FAIL_AT.with(|fail| fail.set(Some(point)));
            let result = tx.replace(&new, &f.live.join("original"));
            FAIL_AT.with(|fail| fail.set(None));
            assert!(result.is_err(), "{point}");
            std::mem::forget(tx);
            let report = f.store.recover();
            assert!(
                matches!(report.as_slice(), [Recovered::RolledBack { .. }]),
                "{point}: {report:?}"
            );
            assert_eq!(fs::read(f.live.join("original")).unwrap(), b"v1", "{point}");
            assert_eq!(fs::read_dir(f.store.root()).unwrap().count(), 0, "{point}");
        }
        // Crash after both renames of a replace, before commit.
        let f = fixture();
        let mut tx = f.store.begin("runtime-repair", None).unwrap();
        let new = staged(&tx, "new", b"v2");
        tx.replace(&new, &f.live.join("original")).unwrap();
        FAIL_AT.with(|fail| fail.set(Some("commit")));
        let dir = tx.dir().to_path_buf();
        assert!(tx.commit().is_err());
        FAIL_AT.with(|fail| fail.set(None));
        // The failed commit dropped (and rolled back) the transaction.
        assert!(!dir.exists());
        assert_eq!(fs::read(f.live.join("original")).unwrap(), b"v1");
    }

    #[test]
    fn recovery_finishes_committed_and_keeps_unreadable_journals() {
        let f = fixture();
        let tx = f.store.begin("runtime-install", None).unwrap();
        let dir = tx.dir().to_path_buf();
        let mut journal = tx.journal().clone();
        std::mem::forget(tx);
        journal.state = State::Committed;
        crate::storage::write_json(&dir.join(JOURNAL), &journal).unwrap();
        assert_eq!(
            f.store.recover(),
            vec![Recovered::Finished {
                kind: "runtime-install".into()
            }]
        );
        assert!(!dir.exists());

        let broken = f.store.root().join("op-2147483646-0-0-broken");
        fs::create_dir(&broken).unwrap();
        fs::write(broken.join(JOURNAL), b"{not json").unwrap();
        assert!(matches!(
            f.store.recover().as_slice(),
            [Recovered::Unreadable { .. }]
        ));
        assert!(broken.exists(), "unreadable journals are never deleted");
    }

    /// Mod deployment seals generation trees read-only (0500/0400). Placing,
    /// rolling back and committing over them must still work.
    #[test]
    fn sealed_generations_roll_back_and_commit() {
        use std::os::unix::fs::PermissionsExt;
        let seal = |path: &Path, mode| {
            fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap()
        };
        let build = |tx: &Transaction, name: &str| {
            let tree = tx.dir().join(name);
            fs::create_dir(&tree).unwrap();
            fs::write(tree.join("plugin.asi"), name).unwrap();
            seal(&tree.join("plugin.asi"), 0o400);
            seal(&tree, 0o500);
            tree
        };
        let f = fixture();
        let mut tx = f.store.begin("mod-deploy", None).unwrap();
        let gen1 = build(&tx, "gen-1");
        tx.place(&gen1, &f.live.join("gen-1")).unwrap();
        tx.commit().unwrap();
        // Replace the live generation, then roll back: gen-1 returns sealed.
        let mut tx = f.store.begin("mod-deploy", None).unwrap();
        let gen2 = build(&tx, "gen-2");
        tx.replace(&gen2, &f.live.join("gen-1")).unwrap();
        tx.rollback().unwrap();
        assert_eq!(fs::read(f.live.join("gen-1/plugin.asi")).unwrap(), b"gen-1");
        assert_eq!(
            fs::metadata(f.live.join("gen-1"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o500
        );
        // Replace and commit: the sealed original is discarded with the journal.
        let mut tx = f.store.begin("mod-deploy", None).unwrap();
        let gen2 = build(&tx, "gen-2");
        tx.replace(&gen2, &f.live.join("gen-1")).unwrap();
        tx.commit().unwrap();
        assert_eq!(fs::read(f.live.join("gen-1/plugin.asi")).unwrap(), b"gen-2");
        assert_eq!(fs::read_dir(f.store.root()).unwrap().count(), 0);
    }

    #[test]
    fn recovery_never_removes_an_object_it_did_not_move() {
        let f = fixture();
        let mut tx = f.store.begin("mod-deploy", None).unwrap();
        let new = staged(&tx, "new", b"ours");
        FAIL_AT.with(|fail| fail.set(Some("intent")));
        assert!(tx.place(&new, &f.live.join("target")).is_err());
        FAIL_AT.with(|fail| fail.set(None));
        std::mem::forget(tx);
        // Someone else creates the path before recovery runs.
        fs::write(f.live.join("target"), b"theirs").unwrap();
        f.store.recover();
        assert_eq!(fs::read(f.live.join("target")).unwrap(), b"theirs");
    }
}

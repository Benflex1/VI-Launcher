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
//! A transaction that recovery could not resolve (an unreadable or newer
//! journal, or a rollback that failed) is listed by
//! [`TransactionStore::unresolved`]. While one exists, [`TransactionStore::begin`]
//! refuses to start another transaction in the store, and callers refuse
//! operations on the installation it names (all managed installations when
//! the journal cannot say which). A warning alone is never enough.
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

/// A transaction that recovery could not resolve. Its files may be half
/// moved, so the operations it affects stay blocked until it is resolved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unresolved {
    pub path: PathBuf,
    /// The installation the journal names. `None` when the journal cannot be
    /// read or names none: every installation the store serves is affected.
    pub installation: Option<InstallationId>,
    pub reason: String,
}

impl Unresolved {
    /// Whether this transaction may have touched `installation`.
    #[cfg(test)]
    pub fn affects(&self, installation: &InstallationId) -> bool {
        self.installation
            .as_ref()
            .is_none_or(|id| id == installation)
    }

    pub fn message(&self) -> String {
        format!(
            "An interrupted operation could not be recovered ({}: {}). Operations that may depend on it are blocked. Restart VI Launcher to retry the recovery; if it keeps failing, see Troubleshooting.",
            self.path.display(),
            self.reason
        )
    }
}

impl TransactionStore {
    pub fn new(root: &Path) -> io::Result<Self> {
        crate::storage::private_dir(root)?;
        Ok(Self {
            root: root.to_path_buf(),
        })
    }

    #[cfg(test)]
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
        // Never start next to a transaction that could not be resolved: its
        // files may overlap this one's and its rollback is still pending.
        if let Some(blocked) = self.unresolved().map_err(io::Error::other)?.first() {
            return Err(io::Error::other(format!(
                "{} Nothing was changed.",
                blocked.message()
            )));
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
                match tx.cleanup() {
                    Ok(()) => report.push(Recovered::Finished { kind }),
                    // The outcome is decided; only the preserved originals
                    // remain. The next recovery removes them.
                    Err(error) => report.push(Recovered::Unreadable {
                        path: tx.dir.clone(),
                        reason: format!("cleanup of a committed operation failed: {error}"),
                    }),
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

    /// Transactions recovery could not resolve: an open journal that was
    /// not rolled back, or a journal that cannot be read or is newer. Read
    /// only. A store directory that cannot be listed is an error, never an
    /// empty answer. Committed leftovers are not listed (their outcome is
    /// decided), nor are directories without a journal (nothing moved), nor
    /// those of another live launcher process.
    pub fn unresolved(&self) -> Result<Vec<Unresolved>, String> {
        let entries = match fs::read_dir(&self.root) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => {
                return Err(format!(
                    "Cannot read the operation journal folder {}: {error}. Operations that may depend on it are blocked.",
                    self.root.display()
                ));
            }
        };
        let own = std::process::id();
        let mut found = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|error| {
                format!(
                    "Cannot read the operation journal folder {}: {error}",
                    self.root.display()
                )
            })?;
            if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                continue;
            }
            let dir = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with(".trash-") {
                continue;
            }
            let owner = name
                .strip_prefix("op-")
                .and_then(|rest| rest.split('-').next())
                .and_then(|pid| pid.parse::<u32>().ok());
            if owner.is_some_and(|pid| pid != own && crate::staging::pid_alive(pid as i32)) {
                continue;
            }
            let (installation, reason) = match crate::storage::json::<Journal>(&dir.join(JOURNAL)) {
                Ok(journal) if journal.version > JOURNAL_VERSION => (
                    None,
                    format!("journal version {} is newer", journal.version),
                ),
                Ok(journal) if journal.state == State::Committed => continue,
                Ok(journal) => (
                    journal.installation,
                    format!("the {} operation was not rolled back", journal.kind),
                ),
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => (None, format!("unreadable journal: {error}")),
            };
            found.push(Unresolved {
                path: dir,
                installation,
                reason,
            });
        }
        found.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(found)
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

    #[cfg(test)]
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

    /// Restores the state before the transaction. Production code rolls
    /// back by dropping the transaction.
    #[cfg(test)]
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

    #[test]
    fn unresolved_transactions_block_new_ones_until_resolved() {
        let f = fixture();
        let id = InstallationId::parse("cnf-v124-amd.0123456789abcdef").unwrap();
        let other = InstallationId::parse("cnf-v124-amd.fedcba9876543210").unwrap();
        // A transaction left open by this process (a failed drop rollback).
        let tx = f.store.begin("remove", Some(&id)).unwrap();
        let open = tx.dir().to_path_buf();
        std::mem::forget(tx);
        // Leftovers that never block: a committed journal, a directory
        // without a journal and a trash directory.
        let committed = f.store.root().join("op-2147483646-0-0-committed");
        fs::create_dir(&committed).unwrap();
        let journal = Journal {
            version: JOURNAL_VERSION,
            kind: "install".into(),
            installation: None,
            created: 1,
            state: State::Committed,
            steps: Vec::new(),
        };
        crate::storage::write_json(&committed.join(JOURNAL), &journal).unwrap();
        fs::create_dir(f.store.root().join("op-2147483646-0-0-empty")).unwrap();
        fs::create_dir(f.store.root().join(".trash-op-1")).unwrap();

        let unresolved = f.store.unresolved().unwrap();
        assert_eq!(unresolved.len(), 1, "{unresolved:?}");
        assert_eq!(unresolved[0].path, open);
        assert!(unresolved[0].affects(&id) && !unresolved[0].affects(&other));
        let error = f.store.begin("install", None).unwrap_err().to_string();
        assert!(error.contains("could not be recovered"), "{error}");

        // An unreadable or newer journal names no installation: it affects all.
        let broken = f.store.root().join("op-2147483646-0-0-broken");
        fs::create_dir(&broken).unwrap();
        fs::write(broken.join(JOURNAL), b"{not json").unwrap();
        let newer = f.store.root().join("op-2147483646-0-0-newer");
        fs::create_dir(&newer).unwrap();
        fs::write(
            newer.join(JOURNAL),
            br#"{"version":99,"kind":"x","installation":null,"created":1,"state":"open","steps":[]}"#,
        )
        .unwrap();
        let unresolved = f.store.unresolved().unwrap();
        assert_eq!(unresolved.len(), 3);
        assert!(
            unresolved
                .iter()
                .filter(|item| item.path != open)
                .all(|item| item.installation.is_none() && item.affects(&other))
        );

        // Recovery rolls back the open one; the unreadable ones stay and block.
        f.store.recover();
        assert!(!open.exists());
        assert!(f.store.begin("install", None).is_err());
        fs::remove_dir_all(&broken).unwrap();
        fs::remove_dir_all(&newer).unwrap();
        assert!(f.store.unresolved().unwrap().is_empty());
        f.store.begin("install", None).unwrap().rollback().unwrap();
    }

    #[test]
    fn a_store_that_cannot_be_listed_is_an_error_not_an_empty_answer() {
        use std::os::unix::fs::PermissionsExt;
        let f = fixture();
        fs::set_permissions(f.store.root(), fs::Permissions::from_mode(0o000)).unwrap();
        let listed = f.store.unresolved();
        let began = f.store.begin("install", None).map(|tx| tx.rollback());
        fs::set_permissions(f.store.root(), fs::Permissions::from_mode(0o700)).unwrap();
        // Root can list anything; the check only means something otherwise.
        // SAFETY: geteuid has no preconditions.
        if unsafe { libc::geteuid() } == 0 {
            return;
        }
        assert!(listed.is_err());
        assert!(began.is_err());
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

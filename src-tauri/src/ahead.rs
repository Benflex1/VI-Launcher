//! Prepares the mods of the next Play while nobody waits for them.
//!
//! Everything that may change what Play has to do first asks for it
//! ([`Ahead::soon`]). One thread waits until the changes stop for a moment and
//! then does what Play would do ([`ModService::prepare`]). It says nothing
//! when that fails: Play tries again and explains it.
//!
//! The work holds neither the engine nor a lock that a terminal command could
//! need. Instead, whoever is about to touch the same files ends it first: Play
//! with mods waits for it ([`Ahead::finish`]), and every other operation stops
//! it ([`Ahead::stop`]), after which it is done later.

use crate::cancel::CancelToken;
use crate::contract::InstallationId;
use crate::mod_contract::ModContract;
use crate::mods::service::ModService;
use crate::{App, engine};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

/// Changes often come in a row: several mods are switched one after another.
const QUIET: Duration = Duration::from_millis(1500);

#[derive(Clone, Default)]
pub struct Ahead(Arc<Shared>);

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
struct State {
    /// When to look whether there is something to prepare.
    due: Option<Instant>,
    /// Stops the work under way.
    work: Option<CancelToken>,
}

/// Work under way, until it is dropped.
pub struct Work {
    ahead: Ahead,
    cancel: CancelToken,
}

impl Drop for Work {
    fn drop(&mut self) {
        self.ahead.lock().work = None;
        self.ahead.0.changed.notify_all();
    }
}

/// What has to be prepared for the next Play.
pub struct Job {
    pub service: ModService,
    pub installation: InstallationId,
    pub contract: ModContract,
    pub work: Work,
}

impl Job {
    pub fn run(self) {
        let now = crate::storage::now();
        let _ = self
            .service
            .prepare(&self.installation, &self.contract, now, &self.work.cancel);
    }
}

impl Ahead {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Something changed that Play may have to act on.
    pub fn soon(&self) {
        self.lock().due = Some(Instant::now() + QUIET);
        self.0.changed.notify_all();
    }

    /// Waits for the work under way, which Play would only do again.
    pub fn finish(&self, cancel: &CancelToken) -> Result<(), String> {
        let mut state = self.lock();
        while state.work.is_some() {
            cancel.check()?;
            let short = Duration::from_millis(100);
            state = match self.0.changed.wait_timeout(state, short) {
                Ok((state, _)) => state,
                Err(poisoned) => poisoned.into_inner().0,
            };
        }
        Ok(())
    }

    /// Stops the work under way, which is done later.
    pub fn stop(&self) {
        let mut state = self.lock();
        if let Some(work) = &state.work {
            work.cancel();
            state.due = Some(Instant::now() + QUIET);
        }
        while state.work.is_some() {
            state = self.wait(state);
        }
    }

    /// Announces work. The caller holds the engine, so that nothing else can
    /// begin between its look at the engine and this.
    pub fn begin(&self) -> Work {
        let cancel = CancelToken::new();
        self.lock().work = Some(cancel.clone());
        Work {
            ahead: self.clone(),
            cancel,
        }
    }

    fn wait<'a>(&self, state: MutexGuard<'a, State>) -> MutexGuard<'a, State> {
        let changed = self.0.changed.wait(state);
        changed.unwrap_or_else(PoisonError::into_inner)
    }

    /// Returns when something is due.
    fn due(&self) {
        let mut state = self.lock();
        loop {
            state = match state.due {
                None => self.wait(state),
                Some(due) => {
                    let left = due.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        state.due = None;
                        return;
                    }
                    match self.0.changed.wait_timeout(state, left) {
                        Ok((state, _)) => state,
                        Err(poisoned) => poisoned.into_inner().0,
                    }
                }
            }
        }
    }

    /// Prepares mods as long as the launcher runs.
    pub fn run(self, app: Weak<Mutex<crate::Engine>>) {
        loop {
            self.due();
            let Some(app) = app.upgrade() else { return };
            if let Some(job) = next(&app) {
                job.run();
            }
        }
    }
}

fn next(app: &App) -> Option<Job> {
    engine(app).ok()?.mods_ahead()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    const SHORT: Duration = Duration::from_millis(50);

    #[test]
    fn play_waits_for_the_work_and_other_operations_stop_it() {
        let ahead = Ahead::default();
        // Nothing under way: nobody waits.
        ahead.finish(&CancelToken::new()).unwrap();
        ahead.stop();
        assert!(ahead.lock().due.is_none());

        let work = ahead.begin();
        let play = {
            let ahead = ahead.clone();
            thread::spawn(move || ahead.finish(&CancelToken::new()))
        };
        thread::sleep(SHORT);
        assert!(!play.is_finished());
        assert!(!work.cancel.is_cancelled());
        drop(work);
        play.join().unwrap().unwrap();

        let work = ahead.begin();
        let other = {
            let ahead = ahead.clone();
            thread::spawn(move || ahead.stop())
        };
        while !work.cancel.is_cancelled() {
            thread::yield_now();
        }
        assert!(!other.is_finished());
        drop(work);
        other.join().unwrap();
        // What was stopped is done later.
        assert!(ahead.lock().due.is_some());
    }

    #[test]
    fn a_cancelled_play_does_not_wait() {
        let ahead = Ahead::default();
        let _work = ahead.begin();
        let cancel = CancelToken::new();
        cancel.cancel();
        assert!(ahead.finish(&cancel).is_err());
    }

    #[test]
    fn changes_in_a_row_are_looked_at_once() {
        let ahead = Ahead::default();
        ahead.soon();
        thread::sleep(SHORT);
        ahead.soon();
        let asked = Instant::now();
        ahead.due();
        assert!(asked.elapsed() >= QUIET - SHORT);
        assert!(ahead.lock().due.is_none());
    }
}

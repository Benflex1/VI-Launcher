//! Backs the saves up after a session, while nobody waits for it.
//!
//! The work holds the operation lease, so nothing else changes the saves
//! meanwhile. Whoever needs that lease next waits for the work
//! ([`After::wait`]) instead of being told that something is going on.

use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

#[derive(Clone, Default)]
pub struct After(Arc<Shared>);

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    done: Condvar,
}

#[derive(Default)]
struct State {
    running: bool,
    failure: Option<String>,
}

/// Says that the work is done, also when it panicked.
struct Running(After);

impl Drop for Running {
    fn drop(&mut self) {
        self.0.lock().running = false;
        self.0.0.done.notify_all();
    }
}

impl After {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs `work`, which must not need the engine: the one who waits for it
    /// may hold that.
    pub fn run(&self, work: impl FnOnce() -> Result<(), String> + Send + 'static) {
        self.lock().running = true;
        let running = Running(self.clone());
        std::thread::spawn(move || {
            if let Err(failure) = work() {
                running.0.lock().failure = Some(failure);
            }
        });
    }

    pub fn wait(&self) {
        let mut state = self.lock();
        while state.running {
            state = match self.0.done.wait(state) {
                Ok(state) => state,
                Err(poisoned) => poisoned.into_inner(),
            };
        }
    }

    /// Why the last work failed, once.
    pub fn failure(&self) -> Option<String> {
        self.lock().failure.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn the_next_operation_waits_and_a_failure_is_told_once() {
        let after = After::default();
        after.wait();
        let (go, gone) = mpsc::channel::<()>();
        after.run(move || {
            gone.recv().unwrap();
            Err("No space left".into())
        });
        let next = {
            let after = after.clone();
            std::thread::spawn(move || after.wait())
        };
        std::thread::sleep(Duration::from_millis(50));
        assert!(!next.is_finished());
        go.send(()).unwrap();
        next.join().unwrap();
        assert_eq!(after.failure().as_deref(), Some("No space left"));
        assert_eq!(after.failure(), None);
    }

    #[test]
    fn a_panic_does_not_keep_the_next_operation_waiting() {
        let after = After::default();
        after.run(|| panic!("on purpose"));
        after.wait();
    }
}

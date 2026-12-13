//! Cooperative cancellation shared by long filesystem operations (archive
//! extraction, staging copies, transactions). A token is cheap to clone; every
//! clone observes the same flag. Operations call [`CancelToken::check`] between
//! bounded units of work and abandon cleanly when it fails.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// The error an operation returns after observing cancellation.
pub const CANCELLED: &str = "The operation was cancelled; nothing was changed.";

#[derive(Clone, Debug, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    /// Requests cancellation. Idempotent. Nothing offers cancellation yet;
    /// tests use it to prove extraction stops between entries.
    #[cfg(test)]
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }

    /// `Err(CANCELLED)` once cancellation was requested.
    pub fn check(&self) -> Result<(), String> {
        if self.is_cancelled() {
            Err(CANCELLED.into())
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clones_share_one_flag() {
        let token = CancelToken::new();
        let clone = token.clone();
        assert!(clone.check().is_ok());
        token.cancel();
        assert_eq!(clone.check().unwrap_err(), CANCELLED);
    }
}

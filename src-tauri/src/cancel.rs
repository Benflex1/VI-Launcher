//! Cooperative cancellation shared by long filesystem operations (archive
//! extraction, staging copies, transactions). A token is cheap to clone; every
//! clone observes the same flag. Operations call [`CancelToken::check`] between
//! bounded units of work and abandon cleanly when it fails.

use std::io::{self, Read};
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

    /// Requests cancellation. Idempotent. A runtime build offers it; tests
    /// also use it to prove extraction stops between entries.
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

    /// Reads from `inner` until cancellation is requested, for hashing and
    /// copying large files.
    pub fn watch<R: Read>(&self, inner: R) -> Watched<'_, R> {
        Watched {
            cancel: self,
            inner,
        }
    }
}

pub struct Watched<'a, R> {
    cancel: &'a CancelToken,
    inner: R,
}

impl<R: Read> Read for Watched<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.cancel.check().map_err(io::Error::other)?;
        self.inner.read(buffer)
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

    #[test]
    fn a_watched_reader_stops_between_two_reads() {
        let token = CancelToken::new();
        let mut reader = token.watch(io::repeat(1));
        let mut buffer = [0; 8];
        assert_eq!(reader.read(&mut buffer).unwrap(), 8);
        token.cancel();
        let error = reader.read(&mut buffer).unwrap_err();
        assert_eq!(error.to_string(), CANCELLED);
    }
}

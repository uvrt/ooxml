//! Progress and cancellation of a long import, for its host.

use crate::{DataError, Location};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Cancels an import from another thread: clone it, hand one to the import
/// ([`ImportWatch::cancel`]) and call [`CancelToken::cancel`] on the other. The import stops
/// at its next check (each chunk, at most 16 MiB of the export apart, and while it waits for
/// another process's build), refused with [`DataError::Cancelled`]. A cancelled import leaves
/// no temporary file and no spool, and lets its lock go.
#[derive(Clone, Default)]
pub struct CancelToken {
    flag: Arc<AtomicBool>,
    /// The host's own cancel, read at each check beside the flag.
    linked: Option<Arc<dyn Fn() -> bool + Send + Sync>>,
}

impl std::fmt::Debug for CancelToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CancelToken")
            .field("cancelled", &self.is_cancelled())
            .field("linked", &self.linked.is_some())
            .finish()
    }
}

impl CancelToken {
    /// A token not cancelled.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A token also cancelled once `cancelled` says so: the bridge from a host's own
    /// cancellation, which is no flag of this crate's (read at each check, never stored).
    #[must_use]
    pub fn linked(cancelled: Arc<dyn Fn() -> bool + Send + Sync>) -> Self {
        Self {
            flag: Arc::default(),
            linked: Some(cancelled),
        }
    }

    /// Cancels every import holding a clone of this token.
    pub fn cancel(&self) {
        self.flag.store(true, Ordering::Relaxed);
    }

    /// Whether [`CancelToken::cancel`] was called, or the host's cancel it is linked to
    /// ([`CancelToken::linked`]) says so.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.flag.load(Ordering::Relaxed) || self.linked.as_ref().is_some_and(|linked| linked())
    }
}

/// Which pass of an import is running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportPhase {
    /// The first read: the bytes hashed into the export's key, outside any lock (a stream
    /// spooled). A store of the key already there ends the import, nothing parsed.
    Key,
    /// The scan: hashing, parsing and typing, outside any lock.
    Scan,
    /// The second pass: writing the store, under the key's lock.
    Build,
}

/// How far an import is, handed to the host's callback at each check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportProgress {
    /// The pass.
    pub phase: ImportPhase,
    /// The export's bytes read in this pass, as decompressed.
    pub bytes: u64,
    /// The export's bytes, when known: a plain file's size in the scan, the scanned bytes
    /// in the build; `None` for a stream or a compressed file's scan.
    pub total_bytes: Option<u64>,
    /// The root's rows (records) read in this pass.
    pub rows: u64,
}

/// What a host watches an import with: a progress callback and a cancel token, both
/// optional ([`ImportWatch::default`] watches nothing).
#[derive(Default)]
pub struct ImportWatch<'a> {
    /// Called at each check (each chunk, at most 16 MiB of the export apart) and at each
    /// pass's end, on the importing thread.
    pub progress: Option<&'a dyn Fn(&ImportProgress)>,
    /// Cancels the import.
    pub cancel: Option<CancelToken>,
}

impl std::fmt::Debug for ImportWatch<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImportWatch")
            .field("progress", &self.progress.is_some())
            .field("cancel", &self.cancel)
            .finish()
    }
}

/// The bytes read between two checks.
pub(crate) const CHECK_BYTES: u64 = 16 << 20;

/// One pass's checks: counts its bytes and rows, reports them and stops when cancelled.
pub(crate) struct Ticker<'w, 'a> {
    watch: &'w ImportWatch<'a>,
    phase: ImportPhase,
    total: Option<u64>,
    bytes: std::cell::Cell<u64>,
    checked_bytes: std::cell::Cell<u64>,
    rows: std::cell::Cell<u64>,
}

impl<'w, 'a> Ticker<'w, 'a> {
    pub(crate) fn new(watch: &'w ImportWatch<'a>, phase: ImportPhase, total: Option<u64>) -> Self {
        Self {
            watch,
            phase,
            total,
            bytes: 0.into(),
            checked_bytes: 0.into(),
            rows: 0.into(),
        }
    }

    /// `n` more bytes read: a check when 16 MiB have passed since the last.
    pub(crate) fn read(&self, n: usize) -> Result<(), DataError> {
        self.bytes.set(self.bytes.get() + n as u64);
        if self.bytes.get() - self.checked_bytes.get() >= CHECK_BYTES {
            return self.check();
        }
        Ok(())
    }

    /// One more root row.
    pub(crate) fn row(&self) {
        self.rows.set(self.rows.get() + 1);
    }

    /// The rows counted so far.
    pub(crate) fn rows(&self) -> u64 {
        self.rows.get()
    }

    /// Refused if cancelled; else the progress reported.
    pub(crate) fn check(&self) -> Result<(), DataError> {
        self.checked_bytes.set(self.bytes.get());
        if self.watch.cancel.as_ref().is_some_and(CancelToken::is_cancelled) {
            return Err(DataError::Cancelled {
                at: Box::new(Location {
                    byte: Some(self.bytes.get()),
                    record: Some(self.rows.get()),
                    ..Location::default()
                }),
            });
        }
        if let Some(progress) = self.watch.progress {
            progress(&ImportProgress {
                phase: self.phase,
                bytes: self.bytes.get(),
                total_bytes: self.total,
                rows: self.rows.get(),
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_linked_token_reads_its_host_cancel_and_its_own_flag() {
        let host = Arc::new(AtomicBool::new(false));
        let seen = Arc::clone(&host);
        let token = CancelToken::linked(Arc::new(move || seen.load(Ordering::Relaxed)));
        let clone = token.clone();
        assert!(!clone.is_cancelled());
        host.store(true, Ordering::Relaxed);
        assert!(clone.is_cancelled());
        let own = CancelToken::linked(Arc::new(|| false));
        own.clone().cancel();
        assert!(own.is_cancelled());
        assert!(!CancelToken::new().is_cancelled());
    }
}

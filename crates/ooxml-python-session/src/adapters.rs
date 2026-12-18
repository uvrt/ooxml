//! Owns: the adapters of the core's ports for a session made from Python (design section
//! 2.3: adapters live in leaf crates): the system clock, a font source with no faces (no
//! tool of this skeleton lays out), a part store that stores nothing, a cache budget
//! that grants every reservation (no cache of this skeleton reserves), and the session's
//! stop.
//!
//! Must not: be reached from the core except through the ports.

use ooxml_base::context::{FaceData, FaceRequest, Timestamp};
use ooxml_base::held::SESSION_CACHES;
use ooxml_base::{BaseError, CacheBudget, Cancel, Clock, Context, FontSource, Limits, Locale, PartStore};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The system's clocks: wall time from `SystemTime`, monotonic time from an `Instant`
/// taken when the session was made, and the thread's CPU time where the system counts it.
pub(crate) struct SystemClock {
    origin: Instant,
}

impl Clock for SystemClock {
    fn now(&self) -> Timestamp {
        let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or(Duration::ZERO);
        Timestamp {
            seconds: i64::try_from(since.as_secs()).unwrap_or(i64::MAX),
            nanos: since.subsec_nanos(),
        }
    }

    fn monotonic(&self) -> Duration {
        self.origin.elapsed()
    }

    /// Linux's: the time the thread has run on a CPU (`/proc/thread-self/schedstat`'s first
    /// field, in nanoseconds). None elsewhere, or where the kernel keeps no such count.
    fn thread_cpu(&self) -> Option<Duration> {
        let stat = std::fs::read_to_string("/proc/thread-self/schedstat").ok()?;
        stat.split_whitespace().next()?.parse().ok().map(Duration::from_nanos)
    }
}

/// No faces through the session's port: a session from Python lays its documents out with
/// the faces of the page engines its host hands it (`WordFonts`), not through this port.
struct NoFonts;

impl FontSource for NoFonts {
    fn face(&self, _: &FaceRequest) -> Result<Option<FaceData>, BaseError> {
        Ok(None)
    }
}

/// Stores nothing: the host keeps the bytes a session saves.
struct NoStore;

impl PartStore for NoStore {
    fn load(&self, _: &str) -> Result<Option<Arc<[u8]>>, BaseError> {
        Ok(None)
    }

    fn store(&self, key: &str, _: Arc<[u8]>) -> Result<(), BaseError> {
        Err(BaseError::Port {
            port: "parts",
            message: format!("this session stores no blobs ({key}): the host keeps saved bytes"),
        })
    }
}

/// Grants every reservation and counts what is held: the session's, and the process's
/// (`ooxml_base::held::SESSION_CACHES`).
#[derive(Default)]
struct Counted(AtomicUsize);

impl CacheBudget for Counted {
    fn reserve(&self, bytes: usize) -> bool {
        self.0.fetch_add(bytes, Ordering::Relaxed);
        SESSION_CACHES.add(bytes);
        true
    }

    fn release(&self, bytes: usize) {
        self.0.fetch_sub(bytes, Ordering::Relaxed);
        SESSION_CACHES.sub(bytes);
    }

    fn used(&self) -> usize {
        self.0.load(Ordering::Relaxed)
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        // (what a cache did not give back goes with the session)
        SESSION_CACHES.sub(*self.0.get_mut());
    }
}

/// The session's own stop: set when the host closes the session, it stops every call in
/// flight at its next safe point.
#[derive(Default)]
pub(crate) struct SessionStop(AtomicBool);

impl SessionStop {
    pub(crate) fn stop(&self) {
        self.0.store(true, Ordering::Release);
    }
}

impl Cancel for SessionStop {
    fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

/// A session's context: these adapters, the default limits, the locale named.
pub(crate) fn context(stop: Arc<SessionStop>, locale: Locale) -> Context {
    Context {
        fonts: Arc::new(NoFonts),
        parts: Arc::new(NoStore),
        clock: Arc::new(SystemClock { origin: Instant::now() }),
        budget: Arc::new(Counted::default()),
        cancel: stop,
        limits: Limits::default(),
        locale,
    }
}

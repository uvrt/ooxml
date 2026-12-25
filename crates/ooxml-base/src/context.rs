//! Owns: the ports through which the pure core is given everything outside it (design
//! section 2.3) -- fonts, stored parts, the clock, the cache budget and cancellation -- and
//! the [`Context`] value that carries them with the limits and the locale.
//!
//! Must not: implement a port that does I/O. Adapters (file-system fonts, the Office
//! bundle, zip on disk, the system clock, a test clock) live in leaf crates; this module
//! holds only the traits and the value that carries them.

use crate::{BaseError, Limits, Locale};
use std::sync::Arc;
use std::time::Duration;

/// A font face asked for by family and style.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FaceRequest {
    /// The family name as a document names it.
    pub family: String,
    /// Bold.
    pub bold: bool,
    /// Italic.
    pub italic: bool,
}

/// A font file's bytes and the face's index in it (for collections).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FaceData {
    /// The whole font file.
    pub bytes: Arc<[u8]>,
    /// The face's index in a collection; 0 for a single face.
    pub index: u32,
}

/// Where fonts come from.
pub trait FontSource: Send + Sync {
    /// The face for `request`, or `None` when the source has none.
    fn face(&self, request: &FaceRequest) -> Result<Option<FaceData>, BaseError>;
}

/// Where packages and other stored blobs are read from and written to, by key.
pub trait PartStore: Send + Sync {
    /// The blob stored under `key`, or `None`.
    fn load(&self, key: &str) -> Result<Option<Arc<[u8]>>, BaseError>;
    /// Store `bytes` under `key`.
    fn store(&self, key: &str, bytes: Arc<[u8]>) -> Result<(), BaseError>;
}

/// A point in time: seconds and nanoseconds since 1970-01-01 UTC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Timestamp {
    /// Whole seconds since the epoch.
    pub seconds: i64,
    /// Nanoseconds within the second.
    pub nanos: u32,
}

/// A moment as clocks where the application's users are show it, cut to the hundredth of a
/// second Excel's `NOW` has (measured; that it cuts and does not round is not).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LocalMoment {
    /// The day, from 1970-01-01.
    pub day: i64,
    /// Hundredths of a second into it.
    pub hundredths: u32,
}

impl LocalMoment {
    const DAY: i64 = 8_640_000;

    /// `at` where clocks show `offset` seconds more than UTC.
    #[must_use]
    pub fn of(at: Timestamp, offset: i64) -> LocalMoment {
        let hundredths = (at.seconds.saturating_add(offset))
            .saturating_mul(100)
            .saturating_add(i64::from(at.nanos / 10_000_000));
        LocalMoment {
            day: hundredths.div_euclid(Self::DAY),
            hundredths: u32::try_from(hundredths.rem_euclid(Self::DAY)).unwrap_or(0),
        }
    }

    /// Its day, and it whole, as Excel counts days from 1900, or from 1904 (1,462 fewer).
    #[must_use]
    #[allow(clippy::cast_precision_loss)] // days, not near the limit
    pub fn serial(self, from_1904: bool) -> (f64, f64) {
        let day = (self.day + if from_1904 { 24_107 } else { 25_569 }) as f64;
        (day, day + f64::from(self.hundredths) / Self::DAY as f64)
    }
}

/// What of the clock a calculated value rests on: at another day, or another moment, it may be
/// another.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum Rests {
    /// Nothing.
    #[default]
    Neither,
    /// The day (`TODAY`).
    Day,
    /// The time of day too (`NOW`).
    Moment,
}

/// What an answer rests on of the clock, and the moment it was given: it is the same at another
/// where [`Resting::holds`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Resting {
    /// What it rests on.
    pub rests: Rests,
    /// The moment.
    pub now: Option<LocalMoment>,
}

impl Resting {
    /// Whether the answer is the same at `now`.
    #[must_use]
    pub fn holds(self, now: Option<LocalMoment>) -> bool {
        match self.rests {
            Rests::Neither => true,
            Rests::Day => self.now.map(|m| m.day) == now.map(|m| m.day),
            Rests::Moment => self.now == now,
        }
    }

    /// This and `other`, both of one call.
    #[must_use]
    pub fn and(self, other: Resting) -> Resting {
        if other.rests > self.rests {
            other
        } else {
            self
        }
    }
}

/// The clock: wall time for stamps (revision dates), monotonic time for deadlines.
pub trait Clock: Send + Sync {
    /// The current wall time.
    fn now(&self) -> Timestamp;
    /// Time since an arbitrary fixed origin, never going backwards.
    fn monotonic(&self) -> Duration;
    /// The CPU time the calling thread has used so far, where the platform's clock gives
    /// it; `None` (by default) where it does not.
    fn thread_cpu(&self) -> Option<Duration> {
        None
    }
}

/// A memory budget that caches reserve from and release to.
pub trait CacheBudget: Send + Sync {
    /// Reserve `bytes`; `false` when the budget cannot give them (the caller evicts or does
    /// without the cache).
    fn reserve(&self, bytes: usize) -> bool;
    /// Give back `bytes` reserved before.
    fn release(&self, bytes: usize);
    /// Bytes reserved now.
    fn used(&self) -> usize;
}

/// Cooperative cancellation, checked in every loop over blocks, pages and records.
pub trait Cancel: Send + Sync {
    /// Whether the work should stop.
    fn is_cancelled(&self) -> bool;

    /// `Err(Cancelled)` when the work should stop.
    fn check(&self) -> Result<(), BaseError> {
        if self.is_cancelled() {
            Err(BaseError::Cancelled)
        } else {
            Ok(())
        }
    }
}

/// A read nothing cancels.
#[derive(Debug, Clone, Copy, Default)]
pub struct NeverCancel;

impl Cancel for NeverCancel {
    fn is_cancelled(&self) -> bool {
        false
    }
}

/// What a session or document gives the core: its ports and its configuration values.
/// Cheap to clone (the ports are shared).
#[derive(Clone)]
pub struct Context {
    /// Fonts.
    pub fonts: Arc<dyn FontSource>,
    /// Stored blobs.
    pub parts: Arc<dyn PartStore>,
    /// The clock.
    pub clock: Arc<dyn Clock>,
    /// The cache budget.
    pub budget: Arc<dyn CacheBudget>,
    /// Cancellation.
    pub cancel: Arc<dyn Cancel>,
    /// Limits on untrusted input.
    pub limits: Limits,
    /// The locale.
    pub locale: Locale,
}

impl std::fmt::Debug for Context {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Context")
            .field("limits", &self.limits)
            .field("locale", &self.locale)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    struct NoFonts;
    impl FontSource for NoFonts {
        fn face(&self, _: &FaceRequest) -> Result<Option<FaceData>, BaseError> {
            Ok(None)
        }
    }
    struct NoParts;
    impl PartStore for NoParts {
        fn load(&self, _: &str) -> Result<Option<Arc<[u8]>>, BaseError> {
            Ok(None)
        }
        fn store(&self, _: &str, _: Arc<[u8]>) -> Result<(), BaseError> {
            Err(BaseError::Port {
                port: "parts",
                message: "read-only".into(),
            })
        }
    }
    struct Fixed;
    impl Clock for Fixed {
        fn now(&self) -> Timestamp {
            Timestamp {
                seconds: 1_700_000_000,
                nanos: 0,
            }
        }
        fn monotonic(&self) -> Duration {
            Duration::ZERO
        }
    }
    struct Budget(AtomicUsize, usize);
    impl CacheBudget for Budget {
        fn reserve(&self, bytes: usize) -> bool {
            let now = self.0.fetch_add(bytes, Ordering::SeqCst) + bytes;
            if now > self.1 {
                self.0.fetch_sub(bytes, Ordering::SeqCst);
            }
            now <= self.1
        }
        fn release(&self, bytes: usize) {
            self.0.fetch_sub(bytes, Ordering::SeqCst);
        }
        fn used(&self) -> usize {
            self.0.load(Ordering::SeqCst)
        }
    }
    struct Flag(AtomicBool);
    impl Cancel for Flag {
        fn is_cancelled(&self) -> bool {
            self.0.load(Ordering::SeqCst)
        }
    }

    #[test]
    fn a_context_carries_its_ports() {
        let cancel = Arc::new(Flag(AtomicBool::new(false)));
        let context = Context {
            fonts: Arc::new(NoFonts),
            parts: Arc::new(NoParts),
            clock: Arc::new(Fixed),
            budget: Arc::new(Budget(AtomicUsize::new(0), 100)),
            cancel: cancel.clone(),
            limits: Limits::default(),
            locale: Locale::default(),
        };
        let shared = context.clone();
        assert!(shared.budget.reserve(60));
        assert!(!context.budget.reserve(60));
        assert_eq!(context.budget.used(), 60);
        assert_eq!(context.cancel.check(), Ok(()));
        cancel.0.store(true, Ordering::SeqCst);
        assert_eq!(shared.cancel.check(), Err(BaseError::Cancelled));
        assert_eq!(context.limits.xml.max_depth, 256);
        assert!(context.parts.store("x", Arc::from(&b"y"[..])).is_err());
        assert_eq!(
            context.fonts.face(&FaceRequest {
                family: "Calibri".into(),
                bold: false,
                italic: false
            }),
            Ok(None)
        );
        assert_eq!(context.clock.now().seconds, 1_700_000_000);
    }
}

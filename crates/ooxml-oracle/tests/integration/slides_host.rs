//! A host of decks for the integration tests that call deck tools through it, as an
//! application does: no fonts, no part store, a still clock, no budget.

#![allow(clippy::unwrap_used)]

use ooxml_base::context::{FaceData, FaceRequest, Timestamp};
use ooxml_base::{BaseError, CacheBudget, Cancel, Clock, Context, FontSource, Limits, Locale, PartStore};
use ooxml_fonts::testing::repo_office_tables;
use ooxml_host::{CallAs, HostBuilder, HostSession, HostSettings};
use ooxml_session::{DocKind, SessionConfig};
use ooxml_session_slides::SlidesFormat;
use serde_json::Value;
use std::sync::Arc;
use std::time::Duration;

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
        Ok(())
    }
}
struct Still;
impl Clock for Still {
    fn now(&self) -> Timestamp {
        Timestamp::default()
    }
    fn monotonic(&self) -> Duration {
        Duration::ZERO
    }
}
struct Unlimited;
impl CacheBudget for Unlimited {
    fn reserve(&self, _: usize) -> bool {
        true
    }
    fn release(&self, _: usize) {}
    fn used(&self) -> usize {
        0
    }
}
struct Never;
impl Cancel for Never {
    fn is_cancelled(&self) -> bool {
        false
    }
}

/// A host of decks with `deck` open as `d1` (slides_batch_refs, slides_checked).
pub fn session(deck: &[u8]) -> HostSession {
    session_with(deck, SlidesFormat::new(repo_office_tables()))
}

/// [`session`] with its decks served by `format`.
pub fn session_with(deck: &[u8], format: SlidesFormat) -> HostSession {
    session_of(deck, format, HostSettings::default())
}

/// [`session_with`] on a host with `settings`.
pub fn session_of(deck: &[u8], format: SlidesFormat, settings: HostSettings) -> HostSession {
    opened(deck, format, settings, Arc::new(Still))
}

/// [`session`] by `clock`.
pub fn session_at(deck: &[u8], clock: Arc<dyn Clock>) -> HostSession {
    let format = SlidesFormat::new(repo_office_tables());
    opened(deck, format, HostSettings::default(), clock)
}

/// [`session_of`] by `clock`.
pub fn opened(deck: &[u8], format: SlidesFormat, settings: HostSettings, clock: Arc<dyn Clock>) -> HostSession {
    let host = Arc::new(HostBuilder::new(settings).deck(format).build());
    let context = Context {
        fonts: Arc::new(NoFonts),
        parts: Arc::new(NoParts),
        clock,
        budget: Arc::new(Unlimited),
        cancel: Arc::new(Never),
        limits: Limits::default(),
        locale: Locale::default(),
    };
    let s = host.session(SessionConfig::default(), context);
    s.open(Arc::from(deck), DocKind::Pptx, "deck.pptx").unwrap();
    s
}

/// The reply to `name` with `arguments`, as JSON.
pub fn call(s: &HostSession, name: &str, arguments: Value) -> Value {
    Value::Object(s.call(name, arguments, &CallAs::default()).unwrap().to_json())
}

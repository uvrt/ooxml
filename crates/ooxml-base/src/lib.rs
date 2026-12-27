//! The bottom of the crate graph (docs/architecture/README.md, section 3, layer 0): what every
//! other crate shares and nothing else.
//!
//! Owns: units and exact arithmetic ([`units`]), the compact form exact lengths are kept in
//! ([`compact`]), content digests ([`digest`]), Python's `difflib` opcodes ([`difflib`]), the limits on
//! untrusted input and the locale as values ([`limits`], [`locale`]), a string as Python's `repr` writes it in messages ([`pyfmt`]), Python's `str` predicates, white space, `float()` and `int()` exactly ([`pystr`]), Python's `min` and `max` of floats ([`pynum`]), SHA-1 and name-based UUIDs as
//! Python makes them ([`sha1`], [`uuid`]), a row's key compared with one spelled a little differently ([`keys`]), the style a run asks its face in ([`style`]), the supply protocol's requests and pieces ([`supply`]), the ports the core is
//! given its I/O through ([`context`]), and the error type for all of these ([`BaseError`]).
//!
//! The bytes the process's caches hold, by kind, as counts ([`held`]: the one global state
//! here, counters only).
//!
//! Must not: do I/O, hold global state beyond [`held`]'s counters, or know about XML, ZIP or
//! any OOXML format. Adapters
//! of the ports (file-system fonts, the system clock, ...) live in leaf crates.
#![forbid(unsafe_code)]

pub mod base64;
pub mod compact;
pub mod context;
pub mod difflib;
pub mod digest;
mod error;
pub mod held;
pub mod keys;
pub mod limits;
pub mod locale;
pub mod pyfmt;
pub mod pynum;
pub mod pystr;
pub mod sha1;
pub mod sha256;
pub mod style;
pub mod supply;
pub mod units;
pub mod uuid;

pub use compact::{Compact, ExactLength};
pub use context::{
    CacheBudget, Cancel, Clock, Context, FontSource, LocalMoment, NeverCancel, PartStore, Resting, Rests,
};
pub use digest::{Digest, DigestKey, Digester};
pub use error::BaseError;
pub use limits::{Limits, MetafileLimits, XmlLimits, ZipLimits, VERSION_CACHE_BYTES};
pub use locale::Locale;
pub use style::Style;
pub use units::{Emu, HalfPoints, Pt4096, Twips, Q};

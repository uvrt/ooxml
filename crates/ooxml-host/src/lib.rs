//! The Rust host (design phase 3, sections 2, 5 and 6; layer 5.2): one [`Host`] per toolbox
//! and one [`HostSession`] per application session, running each call from the name a model
//! wrote to the reply it reads.
//!
//! Owns: how a host is put together ([`HostBuilder`]: every embedder's one way, the formats'
//! settings typed) and what its decks draw with ([`DeckFonts`], read through an embedder's
//! weak [`DeckFontCache`], each host drawing with its own picture caches); the host's tools ([`Catalogue`]: the formats' and its own, what it holds of each
//! beside its spec, the formats' hints and withdrawn tools) and how a name is read
//! ([`hints`]); the roles a call needs and the refusal of one outside them; the call's
//! pipeline ([`HostSession::call`]: one acceptance, the document and its refs, a retry key's
//! repeat, the handler run by the document's format on the version the call reads, the
//! effects applied once its change is published, the checks, the reply's warnings in today's
//! order); the session's stores behind one lock ([`Stores`]); the call's record
//! ([`CallRecord`]) and the retry keys ([`RetryKeys`]); the seam the session tools run
//! through ([`SessionTools`]) and the tools themselves ([`HostTools`]); the documents as the
//! application opens, saves, undoes and closes them ([`Opening`], [`Saved`]); and what the
//! host adds to a format tool's reply (`save_document`'s output behind the save gate,
//! `check`'s validation, `describe`'s problems) and does around one (`check`'s numbers).
//!
//! Each format is a feature, all on by default (`slides`, `word`, `sheets`): it puts itself on
//! a host in a module of its own, and with its feature off its session and tools are not
//! compiled.
//!
//! Must not: know a format past putting it together (a call reaches each as an
//! [`ooxml_session::Format`]), hand a handler a document's head (the format runs it on the
//! version the call reads), or hold the stores' lock while a handler runs.
#![forbid(unsafe_code)]

mod admit;
mod assembly;
mod batch;
mod batch_checks;
mod catalogue;
mod check_values;
mod data;
mod documents;
pub mod hints;
pub mod images;
mod markup;
mod own;
mod own_refs;
mod pipeline;
mod read_batch;
mod records;
mod session;
mod settings;
mod short;
mod tools;
mod values;
mod whole_cells;
mod wrap;

// Each format's place on a host, and what only its host needs.
#[cfg(feature = "slides")]
mod deck;
#[cfg(feature = "slides")]
mod fonts;
#[cfg(feature = "word")]
mod word;
#[cfg(feature = "sheets")]
mod workbook;

pub use assembly::{HostBuilder, HostPlan};
pub use catalogue::{Catalogue, Entry, Own, Seamed};
pub use check_values::KeptIndex;
pub use documents::{DocumentLimits, Held, KeptDataset, OpenRefused, Opening, Saved, REDLINE_OFF};
#[cfg(feature = "slides")]
pub use fonts::{DeckFontCache, DeckFontCounts, DeckFontDirs, DeckFonts};
pub use own::{Batch, BatchDetail, CloseDocument, NewDocument, NewKind, OpenDocument, OwnCall, ReadBlob, SessionTools};
pub use pipeline::{caller_key, NotRun};
pub use records::{digest, shape, CallRecord, RetryKeys};
pub use session::{CallAs, Host, HostSession, HostSettings, Stores};
pub use settings::LIMIT_FIELDS;
pub use tools::HostTools;
pub use values::{might_name_one_value, names_one_value};
pub use whole_cells::{CellsJoin, CELLS_PAGE_ROWS};
pub use wrap::validation_fact;

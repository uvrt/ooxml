//! Word's tools (docs/architecture/README.md, section 3 `ooxml-tools-*`, section 9; layer 4).
//!
//! Owns: each Word tool's definition (a `#[derive(ToolArgs)]` struct with its description
//! as a Markdown file beside it) and its handler: a reading tool's, a function of the
//! typed arguments and a version of the document; an editing tool's, of the typed
//! arguments and the document's editor ([`Editing`]).
//!
//! Each tool registers itself in its own module ([`ooxml_tools::Registrar`] of [`Word`], [`register`]).
//!
//! Must not: hold sessions, documents by id, locks or dispatch (`ooxml-session` does, and
//! hands a handler the version it reads), know providers, or keep state between calls.
//! Every handler is a pure function of its inputs and checks the [`ooxml_base::Cancel`]
//! port in its loops.
#![forbid(unsafe_code)]

mod blobs;
mod check;
mod coverage;
mod describe;
mod document;
mod drawn_reply;
mod find_text;
mod host_facts;
mod laid_reads;
mod objects;
mod originals;
mod pages;
mod placements;
mod planned;
pub mod problems;
mod refusal;
mod registrar;
mod review;
mod sources;
mod spaced_reply;
pub mod strict;
mod structure;
mod style;
mod table_read;
mod text;
mod values;
mod version;
mod word_inspect;
mod word_read;
mod written;

pub use blobs::{Blob, BlobList, Blobs};
pub use check::*;
pub use describe::{describe, summary, Describe, DESCRIBED, NOT_DESCRIBED};
pub use document::*;
pub use drawn_reply::resolve_drawn;
pub use find_text::{find_text, FindStories, FindText};
pub use host_facts::{host_facts, TOOL_HINTS, WITHDRAWN};
pub use ooxml_word_pages::EngineBudgets;
pub use pages::{EnginePages, LayoutLimit, NotLaid, PageSetup, WordLayout};
pub use placements::Placer;
pub use registrar::{register, Word};
pub use spaced_reply::note_spaced;
// A tool group's module exports its tools (`pub use` in its `mod.rs`); the crate exports
// each group whole, so a new tool in a group is named only there.
pub use objects::*;
pub use review::*;
pub use sources::{Cell, Clock, Day, SourceRefused, SourceRows, Sources};
pub use structure::*;
pub use style::*;
pub use text::*;
pub use values::{
    number_texts, scale_values, NumberText, NumberTexts, ReadScale, ReadStep, ScaleValue, ScaleValues, ValueHandle,
};
pub use version::{HostTable, HostTables, LayoutCounts, Others, Owned, Version};
pub use word_inspect::{word_inspect, Detail as InspectDetail, WordInspect};
pub use word_read::{word_read, Story, View, WordRead};
pub use written::Written;

/// What a refusal names of a final view where a cell's end is one Accept All takes away.
pub const CELL_ENDS: &str = "Accept All's cell ends";

/// The document kind these tools serve.
pub const KIND: &str = "docx";

//! Word's read-side model for layout (docs/architecture/README.md, section 3 `ooxml-word`,
//! section 8 "resolve"; phase PL step 2): a version of a document read from its parts as
//! docx2svg reads it, with what layout needs resolved.
//!
//! Owns:
//! - generated `w:` views ([`w`], from `schema/w.views` by `cargo xtask codegen`);
//! - declared properties per level ([`props`], [`value`]), the styles part ([`styles`]),
//!   numbering ([`numbering`]), settings ([`settings`]) and the theme ([`theme`]);
//! - the source model ([`model`]) read in a view of tracked changes, with fields
//!   threaded through each part (the projection's reader), and the layout's path grammar
//!   ([`read`]);
//! - the styles cascade, tables' resolved formats and faces per character slot
//!   ([`resolve`]);
//! - list labels counted as Word counts them, kept incrementally ([`labels`]);
//! - a version's layout model projected from its reading, reusing what is unchanged
//!   ([`projection`], [`WordDocument`]), with its labels and resolved formats ([`Model`]);
//! - stable addressing: block ids, the id ledger and its `docx-ids.1.` state ([`ids`]);
//! - a version as docx-agent's reading tools read it ([`docx`], [`parts`]);
//! - a field's text from a number (its format and switches) and a `SEQ` counted, which the
//!   layout draws and an edit's field update writes alike ([`fieldtext`]).
//! - the spacing around punctuation a text's language wants ([`typography`]).
//!
//! Must not: lay out pages or find the page a field shows (`ooxml-word-layout`, L3), edit, or
//! read another library's internals. Nothing here depends on an interpreter lock: every
//! value is immutable and `Send + Sync`; a [`Model`] is owned by one task at a time.
//!
//! The design calls it `ooxml-word`; the package keeps the name `ooxml-word-model` it was
//! given beside the prototype that held that name (since retired).
#![forbid(unsafe_code)]

pub mod address;
pub mod digest;
pub mod document;
pub mod docx;
mod error;
pub mod fieldtext;
pub mod ids;
pub mod imagemeta;
pub mod labels;
pub mod markdown;
pub mod mc;
pub mod model;
pub mod numbering;
pub mod parts;
pub mod projection;
pub mod props;
pub mod read;
mod resolutions;
pub mod resolve;
pub mod settings;
pub mod stamp;
pub mod styles;
pub mod theme;
pub mod typography;
pub mod value;
pub mod view;
#[rustfmt::skip]
pub mod w;
pub mod xmlread;

pub use document::{Context, Notes, ResolvedParagraph, WordDocument};
pub use error::WordError;
pub use projection::{read_context, Projection, ProjectionStats};
pub use resolutions::{Model, OpenStats};
pub use stamp::WordPackage;

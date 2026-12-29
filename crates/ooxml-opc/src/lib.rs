//! The OPC package (docs/architecture/README.md, section 4, "Packages").
//!
//! Owns: [`Package`], a persistent map from part name to [`PartVersion`] -- raw until read,
//! parsed lazily and once -- with typed [`Relationships`] and [`ContentTypes`], and save:
//! untouched entries raw, touched parts in the write contract's form; the problems a
//! package has as a package ([`problems`]); parts added ([`write`]) and released
//! ([`release`]) as ooxml-edit adds and releases them; parts of another package copied in
//! ([`import`]); a package read where it lies, for reading, its parts streamed
//! ([`StreamedPackage`]), with the refusals of what is no OPC package ([`compound`]) and
//! what a picture part is without decoding it ([`media`]).
//!
//! Must not: know a format's parts (Word, slides, sheets) or its XML vocabulary beyond
//! OPC's own.
#![forbid(unsafe_code)]

pub mod brought;
pub mod compound;
mod content_types;
mod error;
pub mod import;
mod map;
pub mod media;
pub mod merge;
pub mod name;
mod package;
mod pieces;
pub mod problems;
pub mod properties;
pub mod release;
mod rels;
mod scope;
mod streamed;
pub mod write;

pub use content_types::{ContentTypes, CONTENT_TYPES_NS, CONTENT_TYPES_PART};
pub use error::OpcError;
pub use name::PartName;
pub use ooxml_base::Limits;
pub use package::{Package, PartIdentity, PartReader, PartVersion, PartWriter, RawPart, Unwritten};
pub use pieces::{Extent, Piece, Pieces, PiecesReader, Stretch, NO_KEY};
pub use rels::{Relationship, Relationships, RELS_NS};
pub use scope::TreeScope;
pub use streamed::{Media, StreamError, StreamedPackage};

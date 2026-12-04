//! Owns: the session's inputs as Word's tools name them: format-neutral
//! ([`ooxml_tools::blobs`], re-exported here); their lookup and what a call placing a
//! picture reads beside them are `ooxml-tools-pictures`'.
//!
//! Must not: keep blobs (the host keeps them, and checks their size and type when they are
//! registered), or decode them.

pub use ooxml_tools::blobs::{Blob, BlobList, Blobs};

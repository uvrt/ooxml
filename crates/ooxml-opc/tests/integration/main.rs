//! Packages opened, streamed, read and saved, one test binary.
// Tests may unwrap, panic and index (docs/architecture/README.md, section 2.5).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod brought;
mod package;
mod source;
mod stream_corpus;
mod streamed;

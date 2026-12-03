//! A deck through a session end to end: opened, summarised, saved byte for byte, every tool
//! refused not supported with nothing changed, undo of nothing, closed; the ported reads in a
//! `read_batch` ([`read_batch`]); and many writers at once equal to their serial order ([`writers`]).
// Tests may unwrap, panic and index (docs/architecture/README.md, section 2.5).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;
mod deck;
mod read_batch;
mod writers;

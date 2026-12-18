//! Imports, queries and stores of made-up exports, one test binary: each module was a test file of its own.
//! The tests that run in a process of their own (they re-run their binary, or measure its memory)
//! stay test files of their own beside `integration/`.
// Tests may unwrap, panic and index (docs/architecture/README.md, section 2.5).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod cells;
#[path = "../common/mod.rs"]
mod common;
mod envelope;
mod group_join;
mod imperfect;
mod import;
mod locale;
mod nested;
mod query;
mod store;

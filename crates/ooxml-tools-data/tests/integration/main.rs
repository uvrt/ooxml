//! The data tools on made-up exports, one test binary.
//! The tests that run in a process of their own (they re-run their binary, or measure its memory)
//! stay test files of their own beside `integration/`.
// Tests may unwrap, panic and index (docs/architecture/README.md, section 2.5).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod imperfect;
mod keep;
mod nested_tables;
mod quoted;
mod store;
mod tools;

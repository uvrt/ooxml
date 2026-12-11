//! The workbook tools' definitions against xlsx-agent 0.1.43's (each registered tool's export
//! is its golden, `tests/golden/<name>.json`, byte for byte), and the configuration's forms
//! against 0.1's answers (`tests/golden/config.json`); a 5,000-cell call's arguments.

// Tests may unwrap, panic and index (docs/architecture/README.md, section 2.5).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod arguments;
mod config;
mod definitions;

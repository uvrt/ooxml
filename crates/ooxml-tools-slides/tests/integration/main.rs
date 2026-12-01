//! The deck tools' definitions against pptx-agent 0.1.27's: each registered tool's export is
//! its golden (`tests/golden/<name>.json`, written from pptx-agent's `Tool` as the Rust export
//! writes one), byte for byte.

// Tests may unwrap, panic and index (docs/architecture/README.md, section 2.5).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod definitions;

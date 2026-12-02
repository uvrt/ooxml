//! PowerPoint's tools (design section 9; phase 4, S1: the shim).
//!
//! Owns: every tool pptx-agent offers for decks, defined in Rust -- its own (`ppt_*`, [`args`])
//! and the shared ones it serves (`ooxml-tools-shared`'s, `edit_chart`) -- registered for
//! decks ([`register`]); the call a handler is handed ([`DeckCall`], the format's
//! [`Slides`] types); the not-supported refusal every handler answers until its port
//! ([`not_supported`]); what a host holds of the tools beside their specs ([`host_facts`],
//! [`TOOL_HINTS`]); and `ppt_add_picture`'s definition with and without an asset catalogue
//! ([`picture_with_assets`]); the application's minimum text size for decks
//! ([`text_minimums`]); and a deck's problems in the session's shape ([`problems`]).
//!
//! Must not: lay out or draw, or change a deck: a refused call changes nothing.
#![forbid(unsafe_code)]

pub mod args;
mod call;
mod host_facts;
mod minimum;
pub mod problems;
pub mod read;
mod register;

pub use call::{not_supported, DeckCall, Slides, SERVED};
pub use host_facts::{host_facts, picture_with_assets, FIND_ASSET, TOOL_HINTS};
pub use minimum::{text_minimums, TextMinimums, TEXT_KINDS};
pub use register::register;

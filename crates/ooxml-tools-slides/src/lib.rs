//! PowerPoint's tools (design section 9).
//!
//! Owns: every tool pptx-agent offers for decks, defined in Rust -- its own (`ppt_*`, [`args`])
//! and the shared ones it serves (`ooxml-tools-shared`'s, `edit_chart`) -- registered for
//! decks ([`register`]); the call a handler is handed ([`DeckCall`], the format's
//! [`Slides`] types); what a host holds of the tools beside their specs ([`host_facts`],
//! [`TOOL_HINTS`]); and `ppt_add_picture`'s definition with and without an asset catalogue
//! ([`picture_with_assets`], [`svg_with_assets`]); the application's minimum text size for decks
//! ([`text_minimums`]); and a deck's problems in the session's shape ([`problems`]).
//!
//! Also owns a deck edit as a handler makes one ([`edit`]: what it writes on the version it
//! runs on, the shapes it stamps on their first mutation and the ids it draws), which the
//! session's format commits; the editing tools ported ([`text`]: `ppt_set_text`, and the shared
//! `replace_text`'s deck handler); the shape tools ported ([`shapes`]: `ppt_add_shape`,
//! `ppt_add_picture`...); the table tools ported ([`tables`]: `ppt_add_table`); SmartArt's
//! ([`smartart`]: `edit_smartart`); the slide tools ported ([`slides`]: `ppt_add_slide`,
//! `ppt_manage_slides`, `ppt_edit_master`); and the
//! checks every changing deck call's reply carries ([`checks`]); and the records the deck keeps
//! of where its values came from, read whole for the application ([`provenance`]).
//!
//! Must not: lay out or draw, or change a deck but through the editor a call is handed (the
//! session's): a refused call changes nothing.
#![forbid(unsafe_code)]

pub mod args;
mod call;
pub mod charts;
pub mod check;
pub mod checks;
mod codes;
mod compare_slides;
pub mod edit;
mod host_facts;
#[cfg(test)]
mod identity_tests;
mod labels;
mod like_shapes;
mod looks;
mod minimum;
mod place;
pub mod placeholders;
pub mod problems;
pub mod provenance;
pub mod read;
#[cfg(test)]
mod recorder;
mod register;
pub mod render;
pub mod review;
pub mod save_document;
pub mod scales;
pub mod set_properties;
pub mod shapes;
pub mod slide_refs;
pub mod slides;
pub mod smartart;
pub mod tables;
mod targets;
pub mod text;
pub mod undo_scope;

pub use call::{
    clock_at, CheckMemo, DeckCall, DeckChecking, DeckOthers, DeckSources, NoProblems, OpenedProblems, Slides,
    SmallPictures, SERVED,
};
pub use edit::{DeckEdit, DeckEditor, Edited, Working};
pub use host_facts::{host_facts, picture_with_assets, svg_with_assets, FIND_ASSET, TOOL_HINTS};
pub use minimum::{text_minimums, MinContrast, TextMinimums, TEXT_KINDS};
pub use register::register;
pub use render::{DeckDrawing, DrawnSlide, SlideAsk};
pub use shapes::bonded::followed;

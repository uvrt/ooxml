//! A deck through a session end to end: opened, summarised, saved byte for byte, every tool
//! refused not supported with nothing changed, undo of nothing, closed; and many writers at
//! once equal to their serial order ([`writers`]). `read_batch` is the host's: its deck test is
//! ooxml-oracle's `host_read_batch`.
// Tests may unwrap, panic and index (docs/architecture/README.md, section 2.5).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod application_fonts;
mod base_data;
mod chart_locale;
mod charts;
mod common;
mod deck;
mod deck_metadata;
mod default_text;
mod embedded_faces;
mod fallback_fonts;
mod feed;
mod foreign;
mod foreign_ids;
mod imported_tables;
mod inherit;
mod latin_symbols;
mod links;
mod look_default;
mod look_drawings;
mod look_follow;
mod look_icons;
mod look_import;
mod look_readable;
mod look_set;
mod look_shapes;
mod looks;
mod markdown;
mod named_weights;
mod new_deck;
mod one_id;
mod one_typographic_family;
mod opened_problems;
mod redline;
mod resave;
mod shapes;
mod steps;
mod symbols;
mod table_size;
mod table_styles;
mod templates;
mod typefaces;
mod writers;

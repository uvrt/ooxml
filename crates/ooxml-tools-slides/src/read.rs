//! Owns: the deck's reading tools' handlers, served from the deck model: `describe`
//! ([`describe`]), over the shapes of a slide, layout or master as the reads list them
//! ([`sheet`]).
//!
//! Must not: change the deck.

pub mod describe;
pub(crate) mod sheet;

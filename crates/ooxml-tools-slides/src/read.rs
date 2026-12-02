//! Owns: the deck's reading tools' handlers, served from the deck model: `describe`
//! ([`describe`]), `find_text` ([`find_text`]) and `ppt_read_slides` ([`read_slides`], its outline in [`outline`] and
//! [`markdown`]), over the shapes of a slide, layout or master as the reads list them
//! ([`sheet`]).
//!
//! Must not: change the deck.

pub(crate) mod compact;
pub mod describe;
pub mod find_text;
pub(crate) mod geometry;
pub(crate) mod markdown;
pub(crate) mod outline;
pub mod read_slides;
pub(crate) mod sheet;

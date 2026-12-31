//! Owns: the deck's reading tools' handlers, served from the deck model: `describe`
//! ([`describe`]), `find_text` ([`find_text`]), `ppt_read_slides` ([`read_slides`], its outline in [`outline`] and
//! [`markdown`]) and `ppt_design_facts` ([`design_facts`]), over the shapes of a slide, layout or master as the reads list them
//! ([`sheet`]); a deck's own table styles in words ([`table_looks`]).
//!
//! Must not: change the deck.

pub(crate) mod compact;
pub(crate) mod default_text;
pub mod describe;
pub mod design_facts;
pub(crate) mod effects;
pub(crate) mod faces;
pub mod find_text;
pub(crate) mod geometry;
pub(crate) mod markdown;
pub(crate) mod outline;
pub mod read_slides;
mod room;
pub(crate) mod sheet;
pub mod stream;
pub(crate) mod symbols;
mod table_looks;
pub(crate) mod template_ids;
mod write;

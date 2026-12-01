//! The deck model (design section 3, layer 3; phase 4, S1).
//!
//! Owns: one version of a PowerPoint package read as a deck ([`Deck`]): its presentation part,
//! its parts by kind ([`PartKind`]: slides, layouts, masters, notes, the notes master,
//! themes), its slides in presentation order, each with its durable id (`p:sldId/@id`), its
//! layout and its master ([`SlideEntry`]), the slide size and the title property.
//!
//! Saving is the package's: parts nothing touched keep their stored bytes, touched parts are
//! written in the write contract's form (`ooxml-opc`).
//!
//! Must not: lay out or draw (`ooxml-slides-layout`, the render track), edit, or stamp ids:
//! a deck's ids are the file's own (`sldId`, `cNvPr/@id`).
#![forbid(unsafe_code)]

mod deck;

pub use deck::{is_deck, Deck, PartKind, SlideEntry, SlidesError, EMU_PER_POINT};

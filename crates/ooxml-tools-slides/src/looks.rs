//! Owns: the named looks of a deck's shapes ("card", "banner") as the tools take and say them:
//! the words a look is written in ([`words`]). The deck keeps them, and each shape the one
//! it has (`ooxml_slides::looks`); a shape is given one by [`wear`].
//!
//! Must not: write DrawingML.

pub(crate) mod wear;
pub(crate) mod words;

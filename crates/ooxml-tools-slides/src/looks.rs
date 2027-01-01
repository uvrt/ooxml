//! Owns: the named looks of a deck's shapes ("card", "banner") as the tools take and say them:
//! the words a look is written in ([`words`]). The deck keeps them, and each shape the one
//! it has (`ooxml_slides::looks`); a shape is given one by [`wear`], and
//! changes with it by [`follow`].
//!
//! Must not: write DrawingML.

mod facts;
pub(crate) mod follow;
pub(crate) mod wear;
pub(crate) mod words;

//! Owns: the named looks of a deck's shapes ("card", "banner") as the tools take and say them:
//! the words a look is written in ([`words`]). The deck keeps them, and each shape the one
//! it has (`ooxml_slides::looks`); a shape is given one by [`wear`],
//! changes with it by [`follow`], and is held against them all by [`held`]; one from another deck
//! has what it is there by [`arrive`]. An icon's colour and size, and its tile's side, follow by [`icons`].
//!
//! Must not: write DrawingML.

pub(crate) mod arrive;
mod facts;
pub(crate) mod follow;
pub(crate) mod held;
pub(crate) mod icons;
pub(crate) mod wear;
pub(crate) mod words;

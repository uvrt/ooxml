//! Owns: what the caller of [`read`](super::read) knows of the deck a drawing is for ([`Given`]), and it does not.
//!
//! Must not: hold anything of the drawing.

use super::{Images, Looks, Objects, Values};

/// What the caller knows of the deck a drawing is for.
#[derive(Clone, Copy)]
pub struct Given<'g> {
    /// Its colours.
    pub theme: Theme<'g>,
    /// The images the SVG names.
    pub images: Images<'g>,
    /// The values its text names.
    pub values: Values<'g>,
    /// The shapes of the slide.
    pub objects: Objects<'g>,
    /// The deck's looks.
    pub looks: Looks<'g>,
}

/// What a theme colour looks like: the colour a specification (`accent1 lumMod=75%`) comes to.
pub type Theme<'t> = &'t dyn Fn(&str) -> Option<[u8; 3]>;

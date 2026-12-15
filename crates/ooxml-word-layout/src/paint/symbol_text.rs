//! Owns: a span in a symbol face (Symbol, Wingdings...) the drawing cannot draw it in -- no
//! copy of the face (laid out from its recorded advances), or a copy without the codes Word
//! writes (U+F020-U+F0FF) -- drawn as the Unicode it stands for ([`as_unicode`]), in the
//! symbol faces that have it and then [`STAND_IN`], the face a rasteriser is handed for it.
//! Word draws the symbol itself: a list's U+F0B7 bullet in Symbol, in the body and in a
//! table cell alike (`crates/ooxml-oracle/word/observations/missing-face-word.json`).
//!
//! Must not: lay anything out (the layout measured the face's own advances) or name any
//! other span's face.

use super::Span;
use ooxml_fonts::symbols;

/// The face a symbol span drawn as Unicode falls back to after the symbol faces: the face
/// Word lays an absent face out with (`ooxml_fonts::substitutes::word_default_face`), whose
/// copy (or open twin) the drawing hands the rasteriser.
pub const STAND_IN: &str = "Calibri";

/// A symbol span's text as the Unicode it stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AsUnicode {
    /// The text.
    pub text: String,
    /// The faces to draw it in, best first: the symbol faces that have such characters,
    /// then [`STAND_IN`] (the caller names it as its drawing does).
    pub families: &'static [&'static str],
}

/// `span` as Unicode where its face is a symbol face and `draws` (whether the drawing's
/// copy of the span's face draws a character) is false for one of its characters; `None`
/// for any other span.
pub fn as_unicode(span: &Span, draws: impl Fn(char) -> bool) -> Option<AsUnicode> {
    let face = symbols::symbol_face(&span.face)?;
    if span.chars.iter().all(|&ch| draws(ch)) {
        return None;
    }
    let text: String = span.chars.iter().collect();
    Some(AsUnicode {
        text: symbols::translate(face, &text).0,
        families: &symbols::FALLBACK_FAMILIES,
    })
}

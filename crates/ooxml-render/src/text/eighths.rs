//! Owns: a slide's text drawn where it is laid out (decision text-eighths-2026-12-29): the
//! layout's letters advance by whole eighths of a point and are kerned only where the file says
//! so ([`Advances::Eighths`]), which no viewer does by itself, so the drawing says where each
//! letter stands ([`letter_by_letter`]), whatever a viewer thinks of kerning. Text with a line
//! under or through it, which a viewer draws anew for every letter with a place of its own,
//! flows instead, spread evenly from its first letter's place to its last ([`flow`]).
//!
//! Must not: measure (the layout's [`Setting`] does), or place text whose advances add up
//! otherwise: Word's and a chart's.

use super::ligatures::{joins, unkerned};
use super::line::{drawn_apart, letter_spacing, plain_latin, right_to_left, Span};
use crate::context::Painter;
use ooxml_drawingml::drawable::RunProperties;
use ooxml_drawingml::text::Kern;
use ooxml_text::script::{clusters, kept_joined};
use ooxml_text::{letters, Advances, Setting};

/// Whether `text`, a run's with the properties `p`, is drawn with a place for each letter: a
/// slide's, of letters that stand alone, each one place in a viewer's count (no mark on a letter,
/// no character past U+FFFF).
pub(super) fn letter_by_letter(p: &RunProperties, text: &str) -> bool {
    p.kern != Kern::Always
        && !p.underline
        && !p.strikethrough
        && !text.is_empty()
        && text
            .chars()
            .all(|c| u32::from(c) <= 0xFFFF && !joins(c) && !kept_joined(c) && !right_to_left(c))
        && clusters(text).all(|c| c.chars().nth(1).is_none())
}

/// `span`, a slide's drawn without places, set as `set` says: not kerned where the layout did not
/// kern it, and, where it is drawn in the face it was measured in and its line is not ordered from
/// right to left (`whole`), what the rounded advances add shared out between its letters.
pub(super) fn flow(p: &RunProperties, span: &mut Span, set: &Setting<'_>, whole: bool, painter: &Painter<'_>) {
    if set.advances == Advances::Fluid || span.text.is_empty() {
        return;
    }
    if !set.kerned() {
        unkerned(&mut span.styles);
    }
    let own_face = p.font_family.as_deref().is_some_and(|f| !drawn_apart(f, painter));
    if whole || !own_face || !span.text.chars().all(plain_latin) {
        return;
    }
    let count = letters(&span.text).count() as f64;
    span.letter += set.drift(&span.text, painter.measurer) / count;
    span.stretched = true;
    span.styles.retain(|a| a.name != "letter-spacing");
    span.styles.extend(letter_spacing(span.letter));
}

//! Owns: the colours a text sets of its own taken out, so that what is beneath shows again: a run's
//! ([`clear_run_colour`]), a paragraph's ([`clear_paragraph_colours`]), a list style's
//! ([`clear_list_style_colours`]).
//!
//! Must not: say what is beneath (a list style, a table style, a look).

use super::{replace_choice, FILLS};
use ooxml_schema::orders::local as schema;
use ooxml_xml::owned::Owned;

/// The fill a run's `properties` give its text taken out, a gradient or none too.
pub fn clear_run_colour(properties: &mut Owned) {
    replace_choice(properties, &FILLS, None, schema::RUN_PROPERTIES);
}

/// The colours `paragraph` sets taken out: its `a:defRPr`'s, its runs', its breaks' and its end mark's.
pub fn clear_paragraph_colours(paragraph: &mut Owned) {
    for (at, name) in paragraph.elements() {
        let Some(child) = paragraph.at(at) else { continue };
        let properties = match name.as_str() {
            "pPr" => child.child("defRPr"),
            "r" | "fld" | "br" => child.child("rPr"),
            "endParaRPr" => Some(child),
            _ => None,
        };
        if let Some(properties) = properties {
            clear_run_colour(properties);
        }
    }
}

/// The colours the levels of `body`'s own list style set taken out.
pub fn clear_list_style_colours(body: &mut Owned) {
    let Some(styles) = body.child("lstStyle") else { return };
    for (at, _) in styles.elements() {
        if let Some(run) = styles.at(at).and_then(|level| level.child("defRPr")) {
            clear_run_colour(run);
        }
    }
}

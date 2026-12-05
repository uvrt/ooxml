//! Owns: `check`'s `layout` facts on a deck: empty paragraphs left between text (pptx-agent
//! 0.1's `emptyparagraphs.py`, production round 18, Q4). Blank lines used for spacing inside
//! a text box or a table cell drift from a sample's spacing, and nothing else reports them:
//! they fit, and they draw nothing. Every run of them with text on both sides, in one text
//! body, is listed in that body's one entry, `at` the shape or cell as the text tools
//! address it, `paragraphs` from 0 as `256.5/p1` counts them, and `fix` the `ppt_set_text`
//! that writes the text back without them (its paragraphs diffed first, so every other
//! paragraph keeps its formatting).
//!
//! A paragraph is empty when it shows nothing: no text but white space, and nothing beside
//! its runs (a line break, a field, an equation). Leading and trailing empties (an
//! anchor's padding, a placeholder's one paragraph) are not listed. A cell merged into
//! another holds no text of its own and is passed over.
//!
//! Must not: change the deck.

use crate::read::sheet::Sheet;
use ooxml_drawingml::read::text::paragraph_text;
use ooxml_slides::table::{cell, region_at, rows, table_of};
use ooxml_slides::{Deck, SlideEntry, SlidesError};
use ooxml_xml::view::{child, children, elements, local, text};
use ooxml_xml::Element;
use serde_json::{json, Value};

/// The slide's runs of empty paragraphs between text: its shapes in document order (a
/// group's members after it), a table's cells row by row.
///
/// # Errors
/// Where the slide's part cannot be read.
pub fn empty_paragraphs(deck: &Deck, entry: &SlideEntry) -> Result<Vec<Value>, SlidesError> {
    let sheet = Sheet::of(deck, &entry.part)?;
    let mut found = Vec::new();
    for shape in sheet.shapes() {
        let Some(local_id) = &shape.local else {
            continue;
        };
        let address = format!("{}.{local_id}", entry.id);
        if let Some(table) = table_of(shape.element) {
            let columns = child(table, "tblGrid").map_or(0, |g| children(g, "gridCol").count());
            for row in 0..rows(table).count() {
                for column in 0..columns {
                    let region = region_at(table, row, column);
                    if (region.top, region.left) != (row, column) {
                        continue;
                    }
                    if let Some(body) = cell(table, row, column).and_then(|tc| child(tc, "txBody")) {
                        found.extend(runs(&format!("{address}/cell{row},{column}"), body));
                    }
                }
            }
        } else if local(shape.element) == "sp" {
            if let Some(body) = child(shape.element, "txBody") {
                found.extend(runs(&address, body));
            }
        }
    }
    Ok(found)
}

/// Whether a paragraph shows nothing: beside its properties and end mark, only runs of
/// white space.
fn empty(paragraph: &Element) -> bool {
    elements(paragraph).all(|node| match local(node) {
        "pPr" | "endParaRPr" => true,
        "r" => elements(node).all(|part| local(part) != "t" || text(part).trim().is_empty()),
        _ => false,
    })
}

/// The text body's entry, every run of empty paragraphs between text in it listed (one
/// entry, so its fix is the one text); none where it has no such run.
fn runs(address: &str, body: &Element) -> Option<Value> {
    let paragraphs: Vec<&Element> = children(body, "p").collect();
    let blank: Vec<bool> = paragraphs.iter().map(|p| empty(p)).collect();
    let mut removed = Vec::new();
    // each run of empties, kept where text lies on both sides
    let mut start = None;
    for (k, empty) in blank.iter().enumerate() {
        match (empty, start) {
            (true, None) => start = Some(k),
            (false, Some(first)) => {
                if first > 0 {
                    removed.extend(first..k);
                }
                start = None;
            }
            _ => {}
        }
    }
    if removed.is_empty() {
        return None;
    }
    let kept: Vec<String> = paragraphs
        .iter()
        .enumerate()
        .filter(|(n, _)| !removed.contains(n))
        .map(|(_, p)| paragraph_text(p))
        .collect();
    Some(json!({
        "kind": "empty_paragraphs",
        "at": address,
        "paragraphs": removed,
        "fix": {"tool": "ppt_set_text", "items": [{"target": address, "text": kept.join("\n")}]},
    }))
}

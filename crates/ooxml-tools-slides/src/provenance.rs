//! Owns: the records a deck keeps of where its values came from, read whole as the
//! application reads them (pptx-agent 0.1's `Document.provenance()`,
//! `edit/provenance.records`; ooxml-edit's `session.provenance(doc)`): `{shape address:
//! record}` for every graphic frame on the slides with a source record -- in its tags part
//! (`UVRT_PROVENANCE`, a table's or a chart's), or, for a chart frame without that tag, in its
//! chart part (`ooxml_chart::edit::record`) -- and every shape or table whose text keeps
//! values written by reference (`facts`: those whose text is still where they say, beside a
//! table's own record).
//!
//! Every shape of a slide counts, a group's members too (0.1 read the slide's own shapes
//! only; a member keeps facts as any shape does). A record that does not read is left out,
//! as 0.1 left it out.
//!
//! Must not: change the deck, or decide what a record says (the tools that place values do).

use crate::charts::frame_chart_part;
use crate::read::sheet::Sheet;
use crate::slide_refs::cell_of;
use crate::text::facts::text_in;
use ooxml_chart::edit::record_text;
use ooxml_provenance::facts::facts_found;
use ooxml_provenance::{record, VERSION};
use ooxml_slides::provenance::listed;
use ooxml_slides::provenance::tags::{value, FACTS_TAG, PROVENANCE_TAG};
use ooxml_slides::provenance::Cell;
use ooxml_slides::{Deck, SlidesError};
use serde_json::{Map, Value};

/// A deck's records: each `(shape address, record)`.
pub type DeckRecords = Vec<(String, Map<String, Value>)>;

/// Every record the deck keeps, in slide and shape order: `(shape address, record)`, the
/// address as the tools name a shape (`256.4`).
///
/// # Errors
/// Where a slide, its relationships or a tags part cannot be read.
pub fn deck_provenance(deck: &Deck) -> Result<DeckRecords, SlidesError> {
    let package = deck.package();
    let mut out = Vec::new();
    for entry in deck.slides() {
        let sheet = Sheet::of(deck, &entry.part)?;
        for shape in sheet.shapes() {
            let Some(local) = shape.local.as_deref() else {
                continue;
            };
            let tag = |name: &str| -> Result<Option<Map<String, Value>>, SlidesError> {
                Ok(value(package, &entry.part, local, name)?.and_then(|text| record(&text)))
            };
            let mut found = None;
            if shape.kind() == "graphicFrame" {
                found = match tag(PROVENANCE_TAG)? {
                    Some(kept) => Some(kept),
                    None => chart_record(deck, &entry.part, shape.element)?,
                };
            }
            let facts = still_true(shape.element, &listed(tag(FACTS_TAG)?.as_ref(), "facts"));
            if !facts.is_empty() {
                let mut with = found.unwrap_or_else(|| Map::from_iter([("v".to_owned(), Value::from(VERSION))]));
                with.insert("facts".into(), Value::Array(facts));
                found = Some(with);
            }
            if let Some(found) = found {
                out.push((format!("{}.{local}", entry.id), found));
            }
        }
    }
    Ok(out)
}

/// The record a chart frame's chart part keeps; `None` where it shows no chart, or its part
/// keeps none that reads.
fn chart_record(
    deck: &Deck,
    part: &str,
    frame: &ooxml_xml::Element,
) -> Result<Option<Map<String, Value>>, SlidesError> {
    let Some(chart) = frame_chart_part(deck.package(), part, frame) else {
        return Ok(None);
    };
    let Some(tree) = deck.package().tree(&chart)? else {
        return Ok(None);
    };
    Ok(record_text(tree.root()).and_then(record))
}

/// The facts of `kept` whose text is still where they say: the shape's own text, or its
/// table cell's (0.1's `facts_found`), grouped by cell in the order first kept; a fact whose
/// cell is gone is left out.
fn still_true(shape: &ooxml_xml::Element, kept: &[Value]) -> Vec<Value> {
    let mut by_cell: Vec<(Option<Cell>, Vec<Value>)> = Vec::new();
    for fact in kept {
        let cell = cell_of(fact);
        match by_cell.iter_mut().find(|(c, _)| *c == cell) {
            Some((_, listed)) => listed.push(fact.clone()),
            None => by_cell.push((cell, vec![fact.clone()])),
        }
    }
    by_cell
        .into_iter()
        .filter_map(|(cell, listed)| Some(facts_found(&listed, &text_in(shape, cell)?)))
        .flatten()
        .collect()
}

#[cfg(test)]
mod tests;

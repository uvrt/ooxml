//! Owns: the texts a check of numbers reads in a deck (pptx-agent 0.1's
//! `textfacts.number_texts`): each shape's text and each table cell's on the slides the
//! check names (every slide without), the spans written by reference marked (the facts the
//! shape or table keeps that are still true), in slide order.
//!
//! Left out: a table placed with `from` (its frame keeps the record), charts and SmartArt
//! (their text is no paragraph of the slide), footers, dates and slide numbers, speaker
//! notes.
//!
//! Must not: judge a number (the session's numbers check does).

use crate::read::read_slides::slide_numbers;
use crate::read::sheet::Sheet;
use crate::slide_refs::cell_of;
use crate::text::facts::text_in;
use ooxml_provenance::facts::{facts_found, offset};
use ooxml_slides::provenance::tags::{value, FACTS_TAG, PROVENANCE_TAG};
use ooxml_slides::provenance::{listed, Cell};
use ooxml_slides::{Deck, SlideEntry};
use ooxml_tools::{ArgType, IntOrStr, Refusal, ToolError, WayOut};
use ooxml_xml::view::child;
use serde_json::{Map, Value};

/// The placeholders that frame a slide rather than say anything.
const FURNITURE: [&str; 3] = ["ftr", "dt", "sldNum"];

/// One text of a deck a check of numbers reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeckNumberText {
    /// Its address: a shape's (`256.3`), or a table cell's (`256.4/cell1,2`).
    pub at: String,
    /// Its text, paragraphs joined by `\n`.
    pub text: String,
    /// The `(start, end)` character spans of `text` written by reference.
    pub written: Vec<(usize, usize)>,
    /// Its slide's address (`s:256`).
    pub slide: String,
}

/// The texts a check of numbers reads on the slides `scope` names (`slides`; every slide
/// without).
///
/// # Errors
/// `invalid_arguments` for `pages` or `range` (a document's), or a slide the deck does not
/// have; `internal` for a part that cannot be read.
pub fn number_texts(deck: &Deck, scope: &Map<String, Value>) -> Result<Vec<DeckNumberText>, ToolError> {
    let mut out = Vec::new();
    for number in scope_slides(deck, scope)? {
        if let Some(entry) = deck.slides().get(number - 1) {
            slide_texts(deck, entry, &mut out)?;
        }
    }
    Ok(out)
}

/// The slide numbers `scope` names (`slides`; every slide without), refusing a document's
/// `pages` and `range` in 0.1's words.
pub(crate) fn scope_slides(deck: &Deck, scope: &Map<String, Value>) -> Result<Vec<usize>, ToolError> {
    let given = |name: &str| scope.get(name).is_some_and(|v| !v.is_null());
    if given("pages") {
        return Err(refused("a deck has slides, not pages: give slides", "pages"));
    }
    if given("range") {
        return Err(refused(
            "check range names a document's blocks (docx); leave it out here: slides say which slides",
            "range",
        ));
    }
    match scope.get("slides").filter(|v| !v.is_null()) {
        Some(items) => {
            let items = <Vec<IntOrStr<1>> as ArgType>::from_arg(items, "slides")
                .map_err(|e| refused(&format!("{} must be {}", e.at, e.wanted), "slides"))?;
            slide_numbers(deck, &items)
        }
        None => Ok((1..=deck.slides().len()).collect()),
    }
}

/// The texts of the slide `entry`, in its shapes' order, added to `out`.
fn slide_texts(deck: &Deck, entry: &SlideEntry, out: &mut Vec<DeckNumberText>) -> Result<(), ToolError> {
    let package = deck.package();
    let internal = |e: &dyn std::fmt::Display| ToolError::internal(e.to_string(), "number_texts");
    let slide = format!("s:{}", entry.id);
    let sheet = Sheet::of(deck, &entry.part).map_err(|e| internal(&e))?;
    for shape in sheet.shapes() {
        if shape.placeholder_type().is_some_and(|t| FURNITURE.contains(&t)) {
            continue;
        }
        let Some(local) = shape.local.as_deref() else {
            continue;
        };
        let address = format!("{}.{local}", entry.id);
        let tag = |name: &str| value(package, &entry.part, local, name).map_err(|e| internal(&e));
        let facts = || -> Result<Vec<Value>, ToolError> {
            let record = tag(FACTS_TAG)?.and_then(|text| ooxml_provenance::record(&text));
            Ok(listed(record.as_ref(), "facts"))
        };
        let table = child(shape.element, "graphic")
            .and_then(|g| child(g, "graphicData"))
            .and_then(|d| child(d, "tbl"));
        if shape.kind() == "graphicFrame" {
            let Some(table) = table else {
                continue;
            };
            if tag(PROVENANCE_TAG)?.is_some_and(|text| ooxml_provenance::record(&text).is_some()) {
                continue; // placed with `from`: it has its record
            }
            let kept = facts()?;
            let columns = child(table, "tblGrid").map_or(0, |g| ooxml_xml::view::children(g, "gridCol").count());
            let rows = ooxml_xml::view::children(table, "tr").count();
            for row in 0..rows {
                for column in 0..columns {
                    let cell: Cell = (row, column);
                    let text = text_in(shape.element, Some(cell)).unwrap_or_default();
                    if text.trim().is_empty() {
                        continue;
                    }
                    let mine: Vec<Value> = kept.iter().filter(|f| cell_of(f) == Some(cell)).cloned().collect();
                    out.push(DeckNumberText {
                        at: format!("{address}/cell{row},{column}"),
                        written: spans(&text, &facts_found(&mine, &text)),
                        text,
                        slide: slide.clone(),
                    });
                }
            }
            continue;
        }
        if child(shape.element, "txBody").is_none() {
            continue;
        }
        let text = text_in(shape.element, None).unwrap_or_default();
        if text.trim().is_empty() {
            continue;
        }
        let mine: Vec<Value> = facts()?.into_iter().filter(|f| f.get("cell").is_none()).collect();
        out.push(DeckNumberText {
            at: address,
            written: spans(&text, &facts_found(&mine, &text)),
            text,
            slide: slide.clone(),
        });
    }
    Ok(())
}

fn refused(message: &str, field: &str) -> ToolError {
    ToolError::refusal(
        Refusal::InvalidArguments,
        message.to_owned(),
        WayOut::one(Value::from("slides")),
    )
    .at(field)
}

/// Where in `text` the facts' values are: `(start, end)` each, in characters.
fn spans(text: &str, facts: &[Value]) -> Vec<(usize, usize)> {
    facts
        .iter()
        .filter_map(|fact| {
            let whole = |name: &str| {
                fact.get(name)
                    .and_then(Value::as_u64)
                    .and_then(|n| usize::try_from(n).ok())
            };
            let start = offset(text, whole("p")?, whole("at")?)?;
            let value = fact.get("text")?.as_str()?;
            Some((start, start + value.chars().count()))
        })
        .collect()
}

#[cfg(test)]
mod tests;

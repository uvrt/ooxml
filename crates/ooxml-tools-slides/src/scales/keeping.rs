//! Owns: which shapes and tables that have a scale's colours already do not keep the scale yet
//! ([`unkept`]), what a call that only has them keep it says ([`keeps_now`]), and the values a shape's
//! texts hold by reference, which its scales are held against ([`values_written`]).
//!
//! Must not: change the deck (the writer of `style_by_value` does).

use super::{cell_of, facts_still, record_of};
use crate::text::{resolve, Found};
use ooxml_base::pystr::py_space;
use ooxml_slides::kept_scales::with_scale;
use ooxml_slides::provenance::Cell;
use ooxml_slides::Deck;
use ooxml_tools::scales::{Styled, NOTHING_TO_CHANGE};
use ooxml_tools::{Done, ToolError};
use ooxml_xml::Element;

/// The shapes and tables with a value in its step already that do not keep the scale as it is (a deck
/// coloured before shapes kept any), each once, by address.
pub(super) fn unkept(deck: &Deck, styled: &Styled) -> Result<Vec<String>, ToolError> {
    let mut heads: Vec<&str> = Vec::new();
    for target in &styled.right {
        let head = target.split_once('/').map_or(target.as_str(), |(head, _)| head);
        if !heads.contains(&head) {
            heads.push(head);
        }
    }
    let mut out = Vec::new();
    for head in heads {
        let element = resolve(deck, head, "target")?.element(deck);
        if element.is_some_and(|element| with_scale(&element, &styled.kept).is_some()) {
            out.push(head.to_owned());
        }
    }
    Ok(out)
}

/// What a call that colours nothing says instead of nothing to change, where shapes keep its scale by it.
pub(super) fn keeps_now(done: &mut Done, styled: &Styled, unkept: &[String]) {
    if unkept.is_empty() {
        return;
    }
    for warning in done.warnings.iter_mut().filter(|said| *said == NOTHING_TO_CHANGE) {
        let keep = if styled.preview { "would keep" } else { "keep" };
        *warning = format!(
            "no colour to change: every value is in its step or skipped; {} {keep} the scale now, so check knows its colours",
            unkept.join(", ")
        );
    }
}

/// The values written by reference in the texts of `element`, the shape or table `found` names, that
/// are still there, each with its text and its cell.
pub(crate) fn values_written(deck: &Deck, found: &Found, element: &Element) -> Vec<(Option<Cell>, String)> {
    let facts = facts_still(element, record_of(deck, found).as_ref());
    let written = facts.iter().filter_map(|fact| {
        let text = fact.get("text")?.as_str()?;
        Some((cell_of(fact), text.trim_matches(py_space).to_owned()))
    });
    written.collect()
}

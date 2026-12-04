//! Owns: `undo`'s scope on a deck, as pptx-agent 0.1 reads it (`_slide_scope` and
//! `_template_parts`): a slide (`256`, `s:256`) names its part and every part it owns -- the
//! parts reached from it through relationships other than to what slides share (layouts,
//! masters, themes, the notes and handout masters, other slides, the presentation, the
//! comment authors), each with its relationships part -- and its layout and master with
//! theirs, so the latest change to what it shows is found; every layout and master (with its
//! relationships) is what every scope shares.
//!
//! Must not: read a step, or change the deck.

use crate::checks::slide_id_of;
use crate::place::slide_at;
use ooxml_opc::name::rels_for;
use ooxml_opc::Package;
use ooxml_slides::Deck;
use ooxml_tools::ToolError;

/// The relationship types a slide's scope does not follow (by their ending, as 0.1 tests
/// them): to what other slides share, to other slides, and back up to the presentation.
const SHARED_RELATIONSHIPS: [&str; 8] = [
    "/slideLayout",
    "/slideMaster",
    "/slide",
    "/notesMaster",
    "/theme",
    "/handoutMaster",
    "/presentation",
    "/commentAuthors",
];

/// The parts the slide `scope` names owns, then its layout's and master's, each with its
/// relationships part (0.1's `_slide_scope`).
///
/// # Errors
/// `not_found` at `scope`, listing the slides, where no slide has that id.
pub fn slide_scope(deck: &Deck, scope: &str) -> Result<Vec<String>, ToolError> {
    let named = slide_id_of(scope).map_or_else(|| scope.to_owned(), |id| id.to_string());
    let slide = slide_at(deck, &named, "scope")?;
    let mut parts = reachable(deck.package(), &slide.part);
    for template in [&slide.layout, &slide.master].into_iter().flatten() {
        parts.push(template.clone());
        parts.push(rels_for(template));
    }
    Ok(parts)
}

/// Every layout and master of `deck` with its relationships part: what every slide on them
/// shows, so a change to one is no one slide's to take back (0.1's `_template_parts`).
///
/// # Errors
/// The deck's, as an internal error, where its masters or layouts cannot be read.
pub fn template_parts(deck: &Deck) -> Result<Vec<String>, ToolError> {
    let internal = |e: ooxml_slides::SlidesError| ToolError::internal(e.to_string(), "tools-slides:undo_scope");
    let masters = deck.masters().map_err(internal)?;
    let layouts = deck.layouts().map_err(internal)?;
    Ok(masters
        .iter()
        .chain(&layouts)
        .flat_map(|template| [template.part.clone(), rels_for(&template.part)])
        .collect())
}

/// `start` and the parts reached from it through the relationships a slide's scope follows,
/// in the order found (breadth first), each followed by its relationships part -- that one
/// even where it does not exist yet, as an edit may add it (0.1's `reachable_parts`).
/// External targets and missing parts are skipped.
fn reachable(package: &Package, start: &str) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    let mut queue = std::collections::VecDeque::from([start.to_owned()]);
    while let Some(path) = queue.pop_front() {
        if seen.contains(&path) || !package.has_part(&path) {
            continue;
        }
        if let Ok(relationships) = package.relationships(&path) {
            for relationship in relationships.iter() {
                let followed = !SHARED_RELATIONSHIPS.iter().any(|t| relationship.rel_type.ends_with(t));
                if let (Some(target), false, true) = (&relationship.target_part, relationship.external, followed) {
                    queue.push_back(target.clone());
                }
            }
        }
        seen.push(path);
    }
    seen.into_iter()
        .flat_map(|path| {
            let rels = rels_for(&path);
            [path, rels]
        })
        .collect()
}

#[cfg(test)]
mod tests;

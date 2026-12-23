//! Owns: the steps after a text holder's address -- a paragraph (`/pN`) and a run in it
//! (`/pN/rM`) -- read as 0.1's `_step` reads them ([`scope`]), on a shape, a table's cell or a
//! slide's speaker notes (`256/notes/p0`, [`notes_steps`]): `not_found` for a paragraph or run
//! that is not there (saying which are, counted from 0), or a step it does not know.
//!
//! Must not: write anything, or know what a tool does with the scope.

use super::holder::Scope;
use super::{notes_slide, shape_options};
use crate::call::DeckCall;
use ooxml_base::pyfmt::repr_str;
use ooxml_slides::new_parts::notes;
use ooxml_slides::reshape::shape_at;
use ooxml_tools::{Refusal, ToolError, WayOut};
use ooxml_xml::view::{child, local};
use ooxml_xml::Element;
use serde_json::Value;
use std::sync::Arc;

/// Where steps are read: the holder's address as 0.1 writes it in a refusal (`256.2`,
/// `256.2/cell0,1`, `256/notes`), its body as stored, and the shapes listed when a step is
/// not found.
pub(crate) struct Holder<'a> {
    pub address: String,
    pub body: Option<&'a Element>,
    pub options: Vec<String>,
}

/// The steps after the holder (`p1`, `p1/r0`) as a scope, as 0.1's `_step` reads them:
/// `not_found` for a paragraph or run that is not there, or a step it does not know.
///
/// # Errors
/// `not_found`, at `{field}.target`, naming the whole address `target`.
pub(crate) fn scope(holder: &Holder<'_>, target: &str, steps: &str, field: &str) -> Result<Scope, ToolError> {
    if steps.is_empty() {
        return Ok(Scope::Body);
    }
    let address = &holder.address;
    let not_found = |message: String| not_found(&holder.options, target, message, field);
    let unknown = |step: &str| unknown(&holder.options, target, step, field);
    let number = |step: &str, prefix: &str| -> Option<usize> {
        let digits = step.strip_prefix(prefix)?;
        (!digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()))
            .then(|| digits.parse().ok())
            .flatten()
    };
    let mut parts = steps.split('/');
    let first = parts.next().unwrap_or_default();
    let Some(p) = number(first, "p") else {
        return Err(unknown(first));
    };
    let paragraphs: Vec<&Arc<Element>> = holder
        .body
        .map(|b| b.child_elements().filter(|e| local(e) == "p").collect())
        .unwrap_or_default();
    let Some(paragraph) = paragraphs.get(p) else {
        return Err(not_found(there(address, "paragraph", paragraphs.len(), p)));
    };
    let Some(second) = parts.next() else {
        return Ok(Scope::Paragraph(p));
    };
    let Some(r) = number(second, "r") else {
        return Err(unknown(second));
    };
    let runs = paragraph
        .child_elements()
        .filter(|e| matches!(local(e), "r" | "fld"))
        .count();
    if r >= runs {
        return Err(not_found(there(&format!("{address}/p{p}"), "run", runs, r)));
    }
    match parts.next() {
        Some(step) => Err(unknown(step)),
        None => Ok(Scope::Run { paragraph: p, run: r }),
    }
}

/// What `place` has of `kind` (`paragraph`, `run`), when it has no number `asked`: how many
/// and which, counted from 0.
fn there(place: &str, kind: &str, count: usize, asked: usize) -> String {
    let letter = kind.get(..1).unwrap_or_default();
    let last = count.saturating_sub(1);
    let has = match count {
        0 => return format!("{place} has no {kind}s, so no {letter}{asked}"),
        1 => format!("1 {kind}, {letter}0"),
        _ => format!("{count} {kind}s, {letter}0 to {letter}{last}"),
    };
    format!("{place} has {has}; no {letter}{asked} ({kind}s count from {letter}0)")
}

/// A step 0.1's `_step` does not know, refused in its words: `not_found` listing `options`
/// (the shapes there).
pub(crate) fn unknown(options: &[String], target: &str, step: &str, field: &str) -> ToolError {
    let message = format!("cannot resolve {} in address {}", repr_str(step), repr_str(target));
    not_found(options, target, message, field)
}

/// `not_found` at `{field}.target`: `message` after the whole address, `options` the way out.
fn not_found(options: &[String], target: &str, message: String, field: &str) -> ToolError {
    let way_out = WayOut::names(options.to_vec()).unwrap_or_else(|| WayOut::one(Value::from("describe")));
    ToolError::refusal(Refusal::NotFound, format!("{}: {message}", repr_str(target)), way_out)
        .at(format!("{field}.target"))
}

/// `256/notes`, `256/notes/p0` and `256/notes/p0/r1`: the slide (refused as 0.1 refuses one the deck does
/// not have) and the scope in its speaker notes -- a slide without notes has none, so any
/// paragraph is `not_found`, as 0.1 has it. `None` where `target` is not a notes step.
///
/// # Errors
/// As [`notes_slide`] and [`scope`].
pub(crate) fn notes_steps(call: &DeckCall<'_>, target: &str, field: &str) -> Option<Result<(u32, Scope), ToolError>> {
    let (head, steps) = target.split_once('/')?;
    let steps = if steps == "notes" {
        ""
    } else {
        steps.strip_prefix("notes/")?
    };
    let head = head.strip_prefix("s:").unwrap_or(head);
    if head.is_empty() || !head.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some((|| {
        let slide = notes_slide(call.deck, head, target, field)?;
        let part = call.deck.slide(slide).map(|s| s.part.clone()).unwrap_or_default();
        let body = notes_body(call, &part);
        let holder = Holder {
            address: format!("{head}/notes"),
            body: body.as_deref(),
            options: shape_options(call.deck, &part, head),
        };
        Ok((slide, scope(&holder, target, steps, field)?))
    })())
}

/// The text body of the speaker notes of the slide at `slide_part`, where it has notes with
/// one.
fn notes_body(call: &DeckCall<'_>, slide_part: &str) -> Option<Arc<Element>> {
    let package = call.deck.package();
    let part = notes::notes_part(package, slide_part)?;
    let tree = package.tree(&part).ok()??;
    let path = notes::body_path(tree.root())?;
    let shape = shape_at(tree.root(), &path)?;
    child(shape, "txBody").map(|b| Arc::new(b.clone()))
}

#[cfg(test)]
mod tests {
    use super::there;

    #[test]
    fn what_is_there_is_named_and_counted_from_0() {
        assert_eq!(
            there("256.2", "paragraph", 1, 1),
            "256.2 has 1 paragraph, p0; no p1 (paragraphs count from p0)"
        );
        assert_eq!(
            there("256.2", "paragraph", 3, 3),
            "256.2 has 3 paragraphs, p0 to p2; no p3 (paragraphs count from p0)"
        );
        assert_eq!(there("256.2/p0", "run", 0, 0), "256.2/p0 has no runs, so no r0");
    }
}

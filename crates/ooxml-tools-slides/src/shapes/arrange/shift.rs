//! Owns: `ppt_arrange`'s move: the targets shifted by one distance on the slide, a member named
//! with its group moving once, with it ([`outermost`]). What is glued follows as for any other
//! move ([`crate::shapes::moving`]); a connector named itself is moved before the shapes, so an
//! end glued to one that moves lands on its site, and one glued to a shape that stays is put
//! back on it, and said.
//!
//! Must not: move a shape itself (`moving` does), check the deck after the edit or commit.

use super::boxes::outermost;
use super::{address, Answer};
use crate::args::Arrange;
use crate::edit::Working;
use crate::shapes::fit::inherited_frame;
use crate::shapes::glued::{ends, reroute, unique_with_id};
use crate::shapes::moving::{move_by, path_of, placement};
use crate::shapes::{element_now, emu};
use crate::text::Found;
use ooxml_base::pyfmt::general;
use ooxml_slides::ShapeIndex;
use ooxml_tools::{Refusal, ToolError, WayOut};
use ooxml_xml::view::local;
use ooxml_xml::Element;
use serde_json::Value;

/// The property a shape is moved by, as the reply's `unchanged` names it.
const POSITION: &str = "position";

/// The targets moved by `args.dx` and `args.dy`.
///
/// # Errors
/// Neither given (`invalid_arguments`, at `dy`); a shape with no position.
pub(super) fn shift(working: &mut Working, args: &Arrange, targets: &[Found]) -> Result<Answer, ToolError> {
    if args.dx.is_none() && args.dy.is_none() {
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            "move needs a distance in points: dx (right) or dy (down), negative the other way",
            WayOut::names(["dx", "dy"]).unwrap_or_else(|| WayOut::one(Value::from("dy"))),
        )
        .at("dy"));
    }
    let (dx, dy) = (args.dx.unwrap_or(0.0), args.dy.unwrap_or(0.0));
    let by = (emu(dx), emu(dy));
    let shapes = outermost(working, targets)?;
    let mut answer = Answer::default();
    if by == (0, 0) {
        for shape in &shapes {
            answer.judged.note(&address(shape), POSITION, false);
        }
        return Ok(answer);
    }
    // where each is before any moves: none is in another, so none moves another
    let deck = working.deck_now()?;
    let mut going = Vec::new();
    for shape in &shapes {
        let Some(placed) = placement(&deck, working.office(), shape).filter(|p| p.frame.is_some()) else {
            return Err(ToolError::refusal(
                Refusal::Refused,
                format!("{} has no position to move", address(shape)),
                WayOut::names(shapes.iter().filter(|s| *s != shape).map(address))
                    .unwrap_or_else(|| WayOut::one(Value::from("ppt_set_shape"))),
            )
            .at("targets"));
        };
        going.push((shape, placed, element_now(working, shape)?));
    }
    let connector = |element: &Option<Element>| element.as_ref().is_some_and(|e| local(e) == "cxnSp");
    going.sort_by_key(|(_, _, element)| !connector(element));
    for (shape, placed, _) in &going {
        let inherited = inherited_frame(working.deck(), working.office(), &shape.part, &shape.local);
        move_by(working, shape, placed, by, &inherited)?;
    }
    for (shape, _, element) in &going {
        if let Some(element) = element.as_ref().filter(|e| local(e) == "cxnSp") {
            held(working, shape, element, &shapes, &mut answer.warnings)?;
        }
    }
    for shape in &shapes {
        let before = going
            .iter()
            .find(|(s, _, _)| *s == shape)
            .map(|(_, _, element)| element);
        let moved = Some(&element_now(working, shape)?) != before;
        answer.judged.note(&address(shape), POSITION, moved);
    }
    answer.summary = Some(format!(
        "move: {} shape(s) by {}, {} pt",
        answer.judged.split().0.len(),
        general(dx, 6),
        general(dy, 6)
    ));
    Ok(answer)
}

/// The ends of `connector` (its element before the move) glued to shapes that do not move with
/// it put back on them, and said.
///
/// # Errors
/// As [`reroute`].
fn held(
    working: &mut Working,
    connector: &Found,
    element: &Element,
    moved: &[Found],
    warnings: &mut Vec<String>,
) -> Result<(), ToolError> {
    let mut going = Vec::new();
    for shape in moved.iter().filter(|s| s.part == connector.part) {
        going.push(path_of(working, shape)?);
    }
    for (raw, _) in ends(element).into_iter().flatten() {
        let tree = working.tree(&connector.part)?;
        let index = ShapeIndex::of_part(tree.root());
        let Some(path) = unique_with_id(tree.root(), &index, &raw) else {
            continue;
        };
        if going.iter().any(|g| path.starts_with(g)) {
            continue;
        }
        let stays = index.local_at(&path).unwrap_or(&raw);
        warnings.push(format!(
            "{} stays glued to {}.{stays}, which does not move: that end was left on it",
            address(connector),
            connector.sheet
        ));
        reroute(working, &connector.part, &connector.sheet, &path)?;
    }
    Ok(())
}

//! Owns: `ppt_arrange`'s z-order (0.1's `bring_to_front`, `send_to_back`, `bring_forward`,
//! `send_backward`): each shape moved among the members of the element holding it -- in front
//! of them all, behind them all, or one step past its neighbour (PowerPoint steps past the
//! next shape whether or not the two overlap: measured by 0.1) -- the text around it left
//! where it was, as lxml moves an element.
//!
//! Must not: move a shape out of the element holding it.

use crate::args::ArrangeAction;
use crate::edit::Working;
use crate::text::Found;
use ooxml_slides::reshape::with_parent;
use ooxml_tools::ToolError;
use ooxml_xml::owned::{Order, Owned};
use ooxml_xml::view::local;
use ooxml_xml::Element;
use std::sync::Arc;

/// A shape tree's (and a group's) children, in order (`p:spTree`, `p:grpSp`).
pub(super) const GROUP_SHAPE: Order = &[
    &["nvGrpSpPr"],
    &["grpSpPr"],
    &[
        "sp",
        "grpSp",
        "graphicFrame",
        "cxnSp",
        "pic",
        "contentPart",
        "AlternateContent",
    ],
    &["extLst"],
];
/// The members a step forward or back passes (0.1's `SHAPE_TREE_MEMBERS`).
const MEMBERS: [&str; 7] = [
    "sp",
    "grpSp",
    "graphicFrame",
    "cxnSp",
    "pic",
    "contentPart",
    "AlternateContent",
];
/// The members sending to the back goes behind (0.1's `_XFRM_PARENT`).
const SHAPES: [&str; 5] = ["sp", "pic", "cxnSp", "grpSp", "graphicFrame"];

/// `shapes` moved as `action` moves them: front and forward in the order given, back and
/// backward the last first (so that they keep their order among themselves).
///
/// # Errors
/// As [`Working::tree`].
pub(super) fn reorder(working: &mut Working, shapes: &[Found], action: ArrangeAction) -> Result<(), ToolError> {
    let ordered: Vec<&Found> = match action {
        ArrangeAction::Front | ArrangeAction::Forward => shapes.iter().collect(),
        _ => shapes.iter().rev().collect(),
    };
    for shape in ordered {
        match action {
            ArrangeAction::Forward => step(working, shape, true)?,
            ArrangeAction::Backward => step(working, shape, false)?,
            _ => to_end(working, shape, action == ArrangeAction::Front)?,
        }
    }
    Ok(())
}

/// The shape in front of everything in the element holding it, or behind it (0.1's
/// `_reorder`): stamped either way.
fn to_end(working: &mut Working, shape: &Found, front: bool) -> Result<(), ToolError> {
    working.mutating(&shape.part, &shape.local)?;
    rearranged(working, shape, |parent, place| {
        let mut owned = Owned::open(parent);
        if front {
            let moving = owned.remove(place)?;
            owned.insert_ordered(Some(GROUP_SHAPE), moving);
            return Some(owned.close());
        }
        let first = owned
            .elements()
            .into_iter()
            .find(|(_, name)| SHAPES.contains(&name.as_str()))
            .map(|(at, _)| at)?;
        if first == place {
            // departure: the backmost stays (0.1 put it in front of everything)
            return None;
        }
        let moving = owned.remove(place)?;
        owned.insert(if first > place { first - 1 } else { first }, moving);
        Some(owned.close())
    })
}

/// The shape one step forward, past the next member, or back, behind the previous one
/// (0.1's `_step`); nothing, and no stamp, for the frontmost forward or the backmost back.
fn step(working: &mut Working, shape: &Found, forward: bool) -> Result<(), ToolError> {
    let tree = working.tree(&shape.part)?;
    let moves = with_parent(tree.root(), &shape.local, |parent, place| {
        neighbour(parent, place, forward).map(|_| parent.clone())
    });
    if moves.is_none() {
        return Ok(());
    }
    working.mutating(&shape.part, &shape.local)?;
    rearranged(working, shape, |parent, place| {
        let other = neighbour(parent, place, forward)?;
        let mut owned = Owned::open(parent);
        let moving = owned.remove(place)?;
        // the places after the one taken out are one less
        let other = if other > place { other - 1 } else { other };
        let at = if forward { owned.after(other) } else { other };
        owned.insert(at, moving);
        Some(owned.close())
    })
}

/// The place of the member next to the one at `place` (after it, or before), among the
/// children of `parent`.
fn neighbour(parent: &Element, place: usize, forward: bool) -> Option<usize> {
    let members: Vec<usize> = parent
        .children()
        .iter()
        .enumerate()
        .filter(|(_, n)| n.as_element().is_some_and(|e| MEMBERS.contains(&local(e))))
        .map(|(at, _)| at)
        .collect();
    let position = members.iter().position(|at| *at == place)?;
    let next = if forward {
        position.checked_add(1)?
    } else {
        position.checked_sub(1)?
    };
    members.get(next).copied()
}

/// The part of `shape` with the element holding it changed by `change` (handed it and the
/// shape's place there); nothing where `change` makes nothing.
pub(super) fn rearranged(
    working: &mut Working,
    shape: &Found,
    change: impl FnOnce(&Element, usize) -> Option<Element>,
) -> Result<(), ToolError> {
    let tree = working.tree(&shape.part)?;
    if let Some(root) = with_parent(tree.root(), &shape.local, change) {
        working.put(&shape.part, tree.with_root(Arc::new(root)));
    }
    Ok(())
}

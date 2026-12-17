//! Owns: `ppt_arrange`'s duplicate (pptx-agent 0.1's `Shape.duplicate`): a copy of a shape in
//! the same container, last in it, offset in its parent's space; the original stamped first
//! (its first mutation), the copy's shapes under fresh ids from the sheet's ledger, without
//! the original's identity, glued inside to their copies, and with the parts they use
//! carried (`ooxml_slides::copies`: pictures and media shared; a chart, a diagram or a tags
//! part copied for the copy).
//!
//! Must not: check the deck after the edit or commit.

use super::boxes::library;
use super::ledger;
use crate::edit::Working;
use crate::shapes::fit::inherited_frame;
use crate::shapes::moving::{offset_by, placement};
use crate::text::Found;
use ooxml_slides::copies::{renumbered, shape_count, with_relationships_carried};
use ooxml_slides::new_shapes::with_shape_beside;
use ooxml_slides::SlidesError;
use ooxml_tools::ToolError;
use std::sync::Arc;

/// Where its internal errors say they came from.
const WHERE: &str = "tools-slides:duplicate";

/// A copy of `shape` beside it, offset by `dx`, `dy` EMU in its parent's space: the copy.
///
/// # Errors
/// A shape using a relationship a copy cannot carry (`invalid_arguments`); as
/// [`Working::tree`].
pub(super) fn duplicate(working: &mut Working, shape: &Found, (dx, dy): (i64, i64)) -> Result<Found, ToolError> {
    working.mutating(&shape.part, &shape.local)?;
    let tree = working.tree(&shape.part)?;
    let element = ooxml_slides::ShapeIndex::of_part(tree.root())
        .find(&shape.local)
        .and_then(|e| ooxml_slides::reshape::shape_at(tree.root(), &e.path))
        .cloned()
        .ok_or_else(|| ToolError::internal(format!("{}.{} went missing", shape.sheet, shape.local), WHERE))?;
    let ids = working.new_shape_ids(&ledger(shape), &shape.part, shape_count(&element))?;
    let Some(&first) = ids.first() else {
        return Err(ToolError::internal(
            format!("{}.{} holds no shape", shape.sheet, shape.local),
            WHERE,
        ));
    };
    let copy = renumbered(&element, &ids);
    let package = working.package_now()?;
    let carried = match with_relationships_carried(&package, &shape.part, &copy) {
        Ok(carried) => carried,
        Err(SlidesError::Unwritable(message)) => return Err(library(message, "targets")),
        Err(error) => return Err(ToolError::internal(error.to_string(), WHERE)),
    };
    // the parts copied for the copy (a chart, its workbook, ...) as they are
    for read in &carried.read {
        working.depends_on(read);
    }
    let copy = carried.shape;
    working.adopt(&carried.package)?;
    let tree = working.tree(&shape.part)?;
    let root = with_shape_beside(tree.root(), &shape.local, copy)
        .ok_or_else(|| ToolError::internal(format!("{}.{} is in no shape tree", shape.sheet, shape.local), WHERE))?;
    working.put(&shape.part, tree.with_root(Arc::new(root)));
    let copied = Found {
        part: shape.part.clone(),
        sheet: shape.sheet.clone(),
        local: first.to_string(),
    };
    if dx != 0 || dy != 0 {
        let deck = working.deck_now()?;
        if let Some(placed) = placement(&deck, working.office(), &copied).filter(|p| p.frame.is_some()) {
            let inherited = inherited_frame(working.deck(), working.office(), &shape.part, &shape.local);
            offset_by(working, &copied, &placed, (dx, dy), &inherited)?;
        }
    }
    Ok(copied)
}

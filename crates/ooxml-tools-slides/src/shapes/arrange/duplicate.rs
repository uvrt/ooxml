//! Owns: `ppt_arrange`'s duplicate (pptx-agent 0.1's `Shape.duplicate`): a copy of a shape in
//! the same container, last in it, offset in its parent's space; the original stamped first
//! (its first mutation), the copy's shapes under fresh ids from the sheet's ledger, without
//! the original's identity, glued inside to their copies, and with the parts they use
//! carried (`ooxml_slides::copies`: pictures and media shared; a chart, a diagram or a tags
//! part copied for the copy).
//!
//! Cost: a copy changes which shapes the slide holds, so the slide is indexed again for each,
//! and searched for connectors glued to it: many copies grow with copies times shapes. Measured
//! 2026-12-24 (release): 200 copies onto a slide of 400 shapes take 1.2 s, 0.4 s of it here, the
//! rest in the commit and the checks after the call; 100 onto 200 take 0.33 s, 0.09 s here.
//!
//! Must not: check the deck after the edit or commit.

use super::boxes::library;
use super::ledger;
use crate::edit::Working;
use crate::shapes::fit::inherited_frame;
use crate::shapes::moving::{offset_by, placement};
use crate::text::Found;
use ooxml_drawingml::shape_props::Transform;
use ooxml_slides::copies::{renumbered, shape_count, with_relationships_carried};
use ooxml_slides::new_shapes::with_shape_beside;
use ooxml_slides::SlidesError;
use ooxml_slides_layout::resolve::geometry::Placement;
use ooxml_tools::ToolError;
use std::sync::Arc;

/// Where its internal errors say they came from.
const WHERE: &str = "tools-slides:duplicate";

/// A shape to copy, and where it is: the same for each of its copies.
pub(super) struct Original<'a> {
    shape: &'a Found,
    /// Its place and the frame it takes where it states none; `None` where it has no frame.
    placed: Option<(Placement, Transform)>,
}

impl<'a> Original<'a> {
    /// `shape` stamped (its first mutation), and placed.
    ///
    /// # Errors
    /// As [`Working::tree`] and [`Working::deck_now`].
    pub(super) fn of(working: &mut Working, shape: &'a Found) -> Result<Self, ToolError> {
        working.mutating(&shape.part, &shape.local)?;
        let deck = working.deck_now()?;
        let placed = placement(&deck, working.office(), shape).filter(|p| p.frame.is_some());
        let inherited = || inherited_frame(working.deck(), working.office(), &shape.part, &shape.local);
        Ok(Original {
            shape,
            placed: placed.map(|placed| (placed, inherited())),
        })
    }
}

/// A copy of `original` beside it, offset by `dx`, `dy` EMU in its parent's space: the copy.
///
/// # Errors
/// A shape using a relationship a copy cannot carry (`invalid_arguments`); as
/// [`Working::tree`].
pub(super) fn duplicate(working: &mut Working, original: &Original<'_>, by: (i64, i64)) -> Result<Found, ToolError> {
    let shape = original.shape;
    let tree = working.tree(&shape.part)?;
    let element = working
        .index(&tree)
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
    if let Some((placed, inherited)) = original.placed.as_ref().filter(|_| by != (0, 0)) {
        offset_by(working, &copied, placed, by, inherited)?;
    }
    Ok(copied)
}

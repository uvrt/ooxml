//! Owns: what an edit of a slide does to the icons bonded to the cells of its tables
//! (`ooxml_slides::cell_bond`), worked out in one place once the edit is done, whichever it was
//! ([`crate::edit::Working::finish`]): an icon whose row, column or table the edit took away is let go
//! ([`let_go`]), so that a row or a table made later, under an id used again, is not taken for its
//! own. A bond that named no cell before the edit is left as it is.
//!
//! Must not: place an icon, or know which tool made the edit.

use crate::edit::Working;
use ooxml_slides::cell_bond::{any_bond, with_bond, CellBond};
use ooxml_slides::reshape::shape_at;
use ooxml_slides::ShapeIndex;
use ooxml_tools::ToolError;

/// Each icon of a slide the edit wrote, bonded to a cell the slide had before it and has no more,
/// without its bond.
///
/// # Errors
/// As [`Working::tree`].
pub(crate) fn let_go(working: &mut Working) -> Result<(), ToolError> {
    for part in working.slides_written() {
        let Some(before) = working.deck().package().tree(&part).ok().flatten() else {
            continue;
        };
        if !any_bond(before.root()) {
            continue;
        }
        let now = working.tree(&part)?;
        let (had, has) = (ShapeIndex::of_part(before.root()), working.index(&now));
        let gone = has.shapes().iter().filter(|shape| {
            let bond = shape_at(now.root(), &shape.path).and_then(CellBond::of);
            bond.is_some_and(|b| b.cell(before.root(), &had).is_some() && b.cell(now.root(), &has).is_none())
        });
        let gone: Vec<String> = gone.map(|shape| shape.local.clone()).collect();
        for icon in gone {
            working.change_shape(&part, &icon, |shape| Some((with_bond(shape, None)?, ())))?;
        }
    }
    Ok(())
}

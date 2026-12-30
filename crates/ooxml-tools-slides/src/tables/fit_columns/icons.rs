//! Owns: what the icons tied to a table's cells take of their width ([`icons`]): the widest of each cell, and
//! how far from its edge one at its left or right side reaches. One that a person moved out of its cell takes
//! nothing.
//!
//! Must not: move an icon.

use crate::args::AddPictureAnchor;
use crate::checks::Measuring;
use crate::read::sheet::Sheet as Shapes;
use crate::shapes::add_picture::anchor_point;
use crate::shapes::bonded::Side;
use crate::tables::cell_places::{CellPlaces, BARE, TILED};
use crate::text::Found;
use ooxml_slides::cell_bond::any_bond;
use ooxml_slides::{Deck, Sheet, EMU_PER_POINT};
use ooxml_tools::ArgEnum;
use std::collections::HashMap;

/// What the icons of one cell take, EMU of the slide.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct Kept {
    /// The widest one's width.
    pub widest: f64,
    /// How far from the cell's left edge those at its left side reach, and from its right edge.
    pub left: f64,
    pub right: f64,
}

/// By a cell's row and column.
pub(super) type Icons = HashMap<(usize, usize), Kept>;

/// What the icons tied to the table `found` of `deck` take of its cells.
pub(super) fn icons(deck: &Deck, found: &Found, measuring: Measuring<'_>) -> Icons {
    tied(deck, found, measuring).unwrap_or_default()
}

fn tied(deck: &Deck, found: &Found, measuring: Measuring<'_>) -> Option<Icons> {
    let Sheet::Slide(id) = found.sheet else { return None };
    // (most slides have none, and are not looked at further)
    let tree = deck.package().tree(&found.part).ok()??;
    if !any_bond(tree.root()) {
        return None;
    }
    let shapes = Shapes::of(deck, &found.part).ok()?;
    let side = Side::of((deck, deck.slide(id)?), &shapes, measuring)?;
    let places = CellPlaces::on(deck, found, measuring)?;
    let mut icons = Icons::new();
    for icon in &side.icons {
        let Some(cell) = side.cell(&icon.bond).filter(|cell| cell.table == found.local) else {
            continue;
        };
        let at = (cell.row, cell.column);
        if places.under(icon.frame) != Some(at) {
            continue;
        }
        let width = icon.frame.2 as f64;
        let anchor = AddPictureAnchor::from_str_value(icon.bond.anchor).unwrap_or(AddPictureAnchor::Center);
        // (the margin of a wide cell: one that changed with the width would never settle)
        let margin = if icon.tiled { TILED } else { BARE } * EMU_PER_POINT;
        let kept: &mut Kept = icons.entry(at).or_default();
        kept.widest = kept.widest.max(width);
        let across = anchor_point(anchor).0;
        if across == 0.0 {
            kept.left = kept.left.max(margin + width);
        } else if across == 1.0 {
            kept.right = kept.right.max(margin + width);
        }
    }
    Some(icons)
}

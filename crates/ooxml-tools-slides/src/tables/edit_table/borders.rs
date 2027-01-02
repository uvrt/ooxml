//! Owns: the borders `format_cells` is given, read into the lines it writes.
//!
//! Must not: know which cells a line is written on (`ooxml_slides::table::format`).

use crate::args::{EditTableBorders, EditTableSide};
use crate::shapes::{emu, is_inherit};
use crate::text::spec::{colour_refusal, deck_colour};
use ooxml_drawingml::shape_props::{Outline, OutlineColour};
use ooxml_slides::table::format::{Border, Side};
use ooxml_tools::ToolError;

/// The line of each side `borders` names.
///
/// # Errors
/// A colour that is none, in 0.1's words.
pub(super) fn read(borders: &[EditTableBorders]) -> Result<Vec<Border>, ToolError> {
    let bare = Some(solid("tx1")?);
    let mut lines = Vec::with_capacity(borders.len());
    for border in borders {
        if border.color.as_deref().is_some_and(is_inherit) {
            // (whatever width stands beside it)
            lines.extend(sides(border.side).iter().map(|side| Border {
                side: *side,
                line: None,
                bare: None,
            }));
            continue;
        }
        let given = border.color.as_deref().map(solid).transpose()?;
        // no line is no fill: one of width 0 with a colour is still a line to PowerPoint
        let (colour, width) = match emu(border.width) {
            0 => (Some(OutlineColour::Hidden), None),
            width => (given, Some(width)),
        };
        let line = Outline {
            colour,
            width,
            ..Outline::default()
        };
        lines.extend(sides(border.side).iter().map(|side| Border {
            side: *side,
            line: Some(line.clone()),
            bare: bare.clone(),
        }));
    }
    Ok(lines)
}

fn solid(given: &str) -> Result<OutlineColour, ToolError> {
    Ok(OutlineColour::Solid(deck_colour(given).map_err(colour_refusal)?))
}

fn sides(named: EditTableSide) -> &'static [Side] {
    match named {
        EditTableSide::All => &Side::ALL,
        EditTableSide::Top => &[Side::Top],
        EditTableSide::Bottom => &[Side::Bottom],
        EditTableSide::Left => &[Side::Left],
        EditTableSide::Right => &[Side::Right],
    }
}

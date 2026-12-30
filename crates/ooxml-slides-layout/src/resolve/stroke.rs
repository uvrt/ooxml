//! Owns: how wide a very thin line is drawn: a shape's, and a table's border.

use ooxml_drawingml::resolve::{powerpoint_line_width, POWERPOINT_HAIRLINE};

/// The width a shape's line of `stated` EMU is drawn with.
pub(super) fn drawn(stated: f64) -> f64 {
    powerpoint_line_width(stated)
}

/// The width a table's border of `stated` EMU is drawn with: 0 is measured (decision
/// table-lines-2026-12-29), 1 to 1777 are not and are drawn as stated.
pub(super) fn border(stated: f64) -> f64 {
    if stated == 0.0 {
        POWERPOINT_HAIRLINE
    } else {
        stated
    }
}

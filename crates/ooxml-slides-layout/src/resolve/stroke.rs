//! Owns: how wide a line that states a width of 0 is drawn.

/// The width of such a line, EMU: 0.14 pt in the PDFs of PowerPoint for Windows 2612, a table's
/// border and a shape's outline alike (decision table-lines-2026-12-29).
const HAIRLINE: f64 = 1_778.0;

/// The width a line of `stated` EMU is drawn with.
pub(super) fn drawn(stated: f64) -> f64 {
    if stated == 0.0 {
        HAIRLINE
    } else {
        stated
    }
}

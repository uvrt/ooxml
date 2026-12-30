//! Owns: a column's lines moved across their box to its middle (`bodyPr@anchorCtr`).
//!
//! Must not: lay a line out, or move the box.

use super::{Anchor, Column, LineContent};

/// `column`'s text centred across its insets as a block (`anchorCtr`, observations/
/// text-anchorctr-horizontal.json and windows/bullets.json): the block begins where the text area
/// does, so its margins are in it, and is as wide as the line that ends furthest right; each line
/// keeps its alignment within it. The box itself is unchanged ([`Column::offset`] says how far
/// left-aligned text moved).
pub(super) fn centre_across(column: &mut Column) {
    let lines = column.lines.iter().filter(|l| l.width > 0.0);
    let ends = lines.map(|l| l.start + l.drawn_width());
    let block = ends.fold(f64::NEG_INFINITY, f64::max);
    if !block.is_finite() {
        return;
    }
    let d = column.dims;
    let offset = (d.width - d.left - d.right - block) / 2.0;
    // (a centred line's middle is the block's, a right-aligned one's end moves as the block's does)
    let shift = |anchor: Anchor| match anchor {
        Anchor::Start => offset,
        Anchor::Middle => 0.0,
        Anchor::End => -offset,
    };
    for picture in &mut column.pictures {
        let line = column.lines.iter().find(|l| l.paragraph == picture.paragraph);
        picture.x += line.map_or(0.0, |l| shift(l.anchor));
    }
    for line in &mut column.lines {
        let shift = shift(line.anchor);
        line.x += shift;
        line.tab_hang = line.tab_hang.map(|t| t + shift);
        if let LineContent::Text {
            bullet: Some(bullet), ..
        } = &mut line.content
        {
            bullet.x += shift;
        }
    }
    column.offset += offset;
}

//! Owns: a column's lines moved across their box to its middle (`bodyPr@anchorCtr`).
//!
//! Must not: lay a line out, or move the box.

use super::{Anchor, Column, LineContent};

/// `column` moved across its box as a block as wide as its widest line, to the middle of its
/// insets (`anchorCtr`, observations/text-anchorctr-horizontal.json): each line's alignment
/// within the block kept, the box itself unchanged ([`Column::offset`] says how far).
pub(super) fn centre_across(column: &mut Column) {
    let edges = column.lines.iter().filter(|l| l.width > 0.0).map(|l| {
        let width = l.drawn_width();
        let left = match l.anchor {
            Anchor::Start => l.x,
            Anchor::Middle => l.x - width / 2.0,
            Anchor::End => l.x - width,
        };
        (left, left + width)
    });
    let (left, right) = edges.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), (l, r)| {
        (a.min(l), b.max(r))
    });
    if !left.is_finite() {
        return;
    }
    let d = column.dims;
    let shift = d.left + (d.width - d.left - d.right - (right - left)) / 2.0 - left;
    for line in &mut column.lines {
        line.x += shift;
        line.tab_hang = line.tab_hang.map(|t| t + shift);
        if let LineContent::Text {
            bullet: Some(bullet), ..
        } = &mut line.content
        {
            bullet.x += shift;
        }
    }
    for picture in &mut column.pictures {
        picture.x += shift;
    }
    column.offset += shift;
}

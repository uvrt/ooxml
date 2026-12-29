//! Owns: a table's lines after a change of its structure. An edge is stated by the cell on
//! either side of it, and PowerPoint asks one of them ([`super::super::edges`]): a row put in,
//! taken out or merged brings cells together that say different things of the edge they now
//! share, and the line that was seen is lost or another one appears. Here each such edge gets
//! the line it had, on every cell that states it.
//!
//! Must not: touch a table whose cells state no line of their own (its style draws them).

use super::super::edges::{Axis, Lines, OwnLines, Segment};
use super::super::format::{put_line, Side};
use super::super::Region;
use ooxml_xml::owned::Owned;
use ooxml_xml::Element;

/// `line` stated wherever `segment`'s line is.
fn state(table: &mut Owned, lines: &Lines, segment: Segment, line: &Element) {
    for place in lines.stated_by(segment) {
        put_line(table, place, Some(line));
    }
}

/// The lines around the row (column) put in at `new`, a copy of `like` of the table `before`: the
/// edge before it keeps its line, the edge behind it gets the one `like` has there, the edges
/// within it are `like`'s. Put in first or last, it gets the table's outer line too.
pub(super) fn inserted(table: &mut Owned, before: &Element, axis: Axis, new: usize, like: usize) {
    let own = OwnLines::of(before);
    if !own.any() {
        return;
    }
    let lines = Lines::of(&table.clone().close());
    let (count, cross) = (own.lines().count(axis), axis.other());
    for at in 0..own.lines().count(cross) {
        let was = |line| own.told(Segment { axis, line, at });
        let above = was(new);
        let below = if new == count {
            was(count).or(was(like + 1))
        } else {
            was(like + 1)
        };
        for (line, told, side) in [(new, above, axis.near()), (new + 1, below, axis.far())] {
            let segment = Segment { axis, line, at };
            if let Some(told) = told {
                state(table, &lines, segment, told);
                continue;
            }
            for (cell, stated) in lines.stated_by(segment) {
                // the copy's own line, seen or not: this edge has none. And what the next row
                // says of a line that stayed above the new one
                let copied = cell == axis.cell(new, at) && stated == side;
                let left = stated == axis.near() && line == new + 1 && was(new).is_some();
                if copied || left {
                    put_line(table, (cell, stated), None);
                }
            }
        }
    }
    for line in 0..=own.lines().count(cross) {
        let told = own.told(Segment {
            axis: cross,
            line,
            at: like,
        });
        let segment = Segment {
            axis: cross,
            line,
            at: new,
        };
        for (cell, side) in lines.stated_by(segment) {
            // a merge the new row falls inside keeps its first cell's lines
            let mine = axis == Axis::Rows && cell.0 == new || axis == Axis::Columns && cell.1 == new;
            if told.is_some() || mine {
                put_line(table, (cell, side), told);
            }
        }
    }
}

/// The lines around the row (column) `gone` of the table `before`: the edge that is left where it
/// was keeps the line before it, else the one behind it; the table's outer line stays its outer
/// line.
pub(super) fn deleted(table: &mut Owned, before: &Element, axis: Axis, gone: usize) {
    let own = OwnLines::of(before);
    if !own.any() {
        return;
    }
    let lines = Lines::of(&table.clone().close());
    let last = own.lines().count(axis).saturating_sub(1);
    for at in 0..lines.count(axis.other()) {
        let was = |line| own.told(Segment { axis, line, at });
        let told = if gone == last {
            was(gone + 1).or(was(gone))
        } else {
            was(gone).or(was(gone + 1))
        };
        if let Some(told) = told {
            state(table, &lines, Segment { axis, line: gone, at }, told);
        }
    }
}

/// The lines around `area`, whose cells were merged or split: each edge keeps the line it had in
/// the table `before`, and a line that is now inside a merge, or was the far line of the merge
/// that was split, does not stay on its first cell.
pub(super) fn reshaped(table: &mut Owned, before: &Element, area: Region) {
    let own = OwnLines::of(before);
    if !own.any() {
        return;
    }
    let lines = Lines::of(&table.clone().close());
    let first = (area.top, area.left);
    for (side, spans) in [
        (Side::Bottom, area.bottom > area.top),
        (Side::Right, area.right > area.left),
    ] {
        if spans {
            put_line(table, (first, side), None);
        }
    }
    for side in Side::ALL {
        // the first last: a merged cell has one line for all of its length
        for segment in own.lines().edge(area, side).into_iter().rev() {
            if let Some(told) = own.told(segment) {
                state(table, &lines, segment, told);
            }
        }
    }
}

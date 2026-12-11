//! Owns: the restructured sheet's notes and drawings kept on their cells
//! ([`rewrite`]): each note (`comments`, threaded comments, and the note's VML shape) moved
//! with its cell, or gone with it; each drawing anchor moved as its kind says.
//!
//! Measured (crates/ooxml-oracle/excel/observations/structure-excel.json):
//! - a note's VML row and column follow its cell, its box (`x:Anchor`) moves by as many lines
//!   as the cell (Excel places the box in points, so where the lines moved over have their
//!   own sizes its offsets differ from this: decision xlsx-restructure-note-box-2026-12-11);
//! - a `twoCellAnchor` that moves and sizes grows, moves and shrinks as a range does, and goes
//!   when every line it covers is deleted; one that moves without sizing (`editAs="oneCell"`)
//!   keeps its size (its `to` placed by the lines' sizes: [`Sizes`]; where its `from` line is
//!   deleted Excel's is a point shorter: decision xlsx-restructure-onecell-to-2026-12-11);
//!   `editAs="absolute"` (decision xlsx-restructure-absolute-anchor-2026-12-11) and an
//!   `absoluteAnchor` stay; a `oneCellAnchor` follows its cell;
//! - a marker on a deleted line goes to where the lines closed up, its offset 0;
//! - in a move, notes and one-cell anchors follow their cells; a two-cell anchor that moves
//!   and sizes goes with the moved lines when it lies on them (its `to` on them or on the
//!   line after), and else follows the move's insert and then its delete.
//!
//! Must not: give a note's text in a message.

use super::geometry::Sizes;
use super::lines::{Line, Lines};
use super::sheet::Ctx;
use super::Tally;
use crate::address::Cell;
use crate::SheetsError;
use ooxml_opc::Package;
use ooxml_xml::owned::Owned;
use ooxml_xml::Element;
use std::sync::Arc;

/// `package` with the notes and drawings of the sheet `part` kept on their cells.
///
/// # Errors
/// A part that cannot be read.
pub(super) fn rewrite(
    mut package: Package,
    part: &str,
    ctx: &Ctx<'_>,
    tally: &mut Tally,
    before: &Element,
    digit: u32,
) -> Result<Package, SheetsError> {
    let after = package.tree(part)?.map(|t| Arc::clone(t.root()));
    let sizes = after.map(|after| {
        (
            Sizes::of(before, ctx.lines.axis, digit),
            Sizes::of(&after, ctx.lines.axis, digit),
        )
    });
    let rels = package.relationships(part)?;
    for rel in rels.iter() {
        let Some(target) = rel
            .target_part
            .as_deref()
            .filter(|t| !rel.external && package.has_part(t))
        else {
            continue;
        };
        let kind = rel.rel_type.rsplit('/').next().unwrap_or_default();
        package = match kind {
            "comments" | "threadedComment" => cells_of(package, target, ctx, tally, kind == "comments")?,
            "vmlDrawing" => notes(package, target, ctx)?,
            "drawing" => drawing(package, target, ctx, tally, sizes.as_ref())?,
            _ => package,
        };
    }
    Ok(package)
}

/// A comments part's (or threaded comments part's) items moved with their cells; those on
/// deleted cells gone (`count`: notes counted once, from the legacy part).
fn cells_of(
    package: Package,
    part: &str,
    ctx: &Ctx<'_>,
    tally: &mut Tally,
    count: bool,
) -> Result<Package, SheetsError> {
    let Some(tree) = package.tree(part)? else {
        return Ok(package);
    };
    let mut root = Owned::open(tree.root());
    each_with_ref(&mut root, &mut |item| {
        let Some(cell) = item.attr("ref").and_then(|r| Cell::parse(r).ok()) else {
            return true;
        };
        match ctx.cell(cell) {
            Some(to) => {
                item.set_attr("ref", &super::a1(to));
                true
            }
            None => {
                if count {
                    tally.removed("notes");
                }
                false
            }
        }
    });
    Ok(package.with_tree(part, tree.with_root(Arc::new(root.close())))?)
}

/// Each element below `owned` with a `ref` attribute given to `keep`; taken out where it
/// says no.
fn each_with_ref(owned: &mut Owned, keep: &mut dyn FnMut(&mut Owned) -> bool) {
    for (place, _) in owned.elements().into_iter().rev() {
        let Some(child) = owned.at(place) else { continue };
        if child.attr("ref").is_some() {
            if !keep(child) {
                owned.remove(place);
            }
        } else {
            each_with_ref(child, keep);
        }
    }
}

/// The VML notes of a legacy drawing kept on their cells (the part read as text: VML is
/// written loosely); a note on a deleted cell gone.
fn notes(package: Package, part: &str, ctx: &Ctx<'_>) -> Result<Package, SheetsError> {
    let Some(data) = package.read(part)? else {
        return Ok(package);
    };
    let text = String::from_utf8_lossy(&data).into_owned();
    let mut out = String::with_capacity(text.len());
    let mut rest = text.as_str();
    while let Some(start) = rest.find("<v:shape ") {
        let Some(len) = rest[start..].find("</v:shape>").map(|e| e + "</v:shape>".len()) else {
            break;
        };
        out.push_str(&rest[..start]);
        let shape = &rest[start..start + len];
        if let Some(new) = note(shape, ctx) {
            out.push_str(&new);
        }
        rest = &rest[start + len..];
    }
    out.push_str(rest);
    if out == text {
        return Ok(package);
    }
    Ok(package.with_bytes(part, Arc::from(out.into_bytes())))
}

/// One VML shape: a note moved with its cell (`None`: its cell is gone); anything else as it is.
fn note(shape: &str, ctx: &Ctx<'_>) -> Option<String> {
    let (Some(row), Some(column)) = (tag(shape, "x:Row"), tag(shape, "x:Column")) else {
        return Some(shape.to_owned());
    };
    let (Ok(row), Ok(column)) = (row.trim().parse::<u32>(), column.trim().parse::<u32>()) else {
        return Some(shape.to_owned());
    };
    let at = Cell {
        row: row + 1,
        column: column + 1,
    };
    let to = ctx.cell(at)?;
    let delta = i64::from(to.row) - i64::from(at.row) + i64::from(to.column) - i64::from(at.column);
    let mut out = shape
        .replacen(
            &format!("<x:Row>{row}</x:Row>"),
            &format!("<x:Row>{}</x:Row>", to.row - 1),
            1,
        )
        .replacen(
            &format!("<x:Column>{column}</x:Column>"),
            &format!("<x:Column>{}</x:Column>", to.column - 1),
            1,
        );
    if let Some(anchor) = tag(&out, "x:Anchor").map(str::to_owned) {
        let lines = match ctx.lines.axis {
            Line::Row => [2, 6],
            Line::Column => [0, 4],
        };
        let parts: Vec<String> = anchor
            .split(',')
            .enumerate()
            .map(|(i, p)| match p.trim().parse::<i64>() {
                Ok(n) if lines.contains(&i) => format!("{}{}", lead(p), (n + delta).max(0)),
                _ => p.to_owned(),
            })
            .collect();
        out = out.replacen(&anchor, &parts.join(","), 1);
    }
    Some(out)
}

/// The white space a list item starts with.
fn lead(item: &str) -> &str {
    &item[..item.len() - item.trim_start().len()]
}

/// The text of the first `<name>…</name>` in `text`.
fn tag<'t>(text: &'t str, name: &str) -> Option<&'t str> {
    let open = format!("<{name}>");
    let start = text.find(&open)? + open.len();
    let end = text[start..].find(&format!("</{name}>"))?;
    Some(&text[start..start + end])
}

/// A drawing's anchors kept on their cells, as each anchor's kind says.
fn drawing(
    package: Package,
    part: &str,
    ctx: &Ctx<'_>,
    tally: &mut Tally,
    sizes: Option<&(Sizes, Sizes)>,
) -> Result<Package, SheetsError> {
    let Some(tree) = package.tree(part)? else {
        return Ok(package);
    };
    let mut root = Owned::open(tree.root());
    for (place, name) in root.elements().into_iter().rev() {
        let Some(anchor) = root.at(place) else { continue };
        let keep = match (name.as_str(), anchor.attr("editAs")) {
            ("twoCellAnchor", None | Some("twoCell")) => sized(anchor, ctx.lines),
            ("twoCellAnchor", Some("oneCell")) | ("oneCellAnchor", _) => {
                moved(anchor, ctx.lines, sizes);
                true
            }
            _ => true,
        };
        if !keep {
            root.remove(place);
            tally.removed("drawings");
        }
    }
    Ok(package.with_tree(part, tree.with_root(Arc::new(root.close())))?)
}

/// The marker child (`from`, `to`) of an anchor: its line along the axis (1-based) and
/// whether it is there.
fn marker_line(anchor: &mut Owned, marker: &str, lines: &Lines) -> Option<u32> {
    let m = anchor.child(marker)?;
    let name = axis_name(lines.axis);
    m.child(name)?.text().trim().parse::<u32>().ok().map(|n| n + 1)
}

fn axis_name(axis: Line) -> &'static str {
    match axis {
        Line::Row => "row",
        Line::Column => "col",
    }
}

/// A marker set to line `n` (1-based); its offset 0 where `reset`.
fn set_marker(anchor: &mut Owned, marker: &str, axis: Line, n: u32, reset: bool) {
    let Some(m) = anchor.child(marker) else { return };
    if let Some(line) = m.child(axis_name(axis)) {
        line.set_text(&(n - 1).to_string());
    }
    if reset {
        if let Some(offset) = m.child(&format!("{}Off", axis_name(axis))) {
            offset.set_text("0");
        }
    }
}

/// Where line `n` goes: its new number, or where the lines closed up (and the offset 0).
fn closed_line(n: u32, lines: &Lines) -> (u32, bool) {
    match lines.line(n) {
        Some(m) => (m, false),
        None => {
            let after = (n..=lines.axis.limit())
                .find(|m| !lines.deleted(*m))
                .and_then(|m| lines.line(m))
                .unwrap_or(lines.axis.limit());
            (after, true)
        }
    }
}

/// A move-and-size anchor; false when every line it covers is deleted. In a move, one that
/// starts on a moved line and ends on one, or on the line after them, goes with them, its
/// size kept; any other is what the move's insert, then its delete, make of it (measured:
/// the plan_move_* drawings Inside and Across, move_column_E_before_B; decision
/// xlsx-move-drawing-2026-12-11 for the two cases Excel places otherwise).
fn sized(anchor: &mut Owned, lines: &Lines) -> bool {
    let (Some(from), Some(to)) = (marker_line(anchor, "from", lines), marker_line(anchor, "to", lines)) else {
        return true;
    };
    if let (Some((insert, delete)), Some(m)) = (lines.steps(), lines.moved) {
        if !(lines.carried(from, from) && to <= m.last + 1) {
            return sized(anchor, &insert) && sized(anchor, &delete);
        }
        let landed = lines.line(from).unwrap_or(from);
        let end = i64::from(to) + i64::from(landed) - i64::from(from);
        set_marker(anchor, "from", lines.axis, landed, false);
        set_marker(anchor, "to", lines.axis, u32::try_from(end.max(1)).unwrap_or(1), false);
        return true;
    }
    if !lines.insert && (from..=to).all(|n| lines.deleted(n)) {
        return false;
    }
    let (a, b, reset_a, reset_b) = if lines.insert {
        let (a, b) = lines.span(from, to).unwrap_or((from, to));
        (a, b, false, false)
    } else {
        let (a, ra) = closed_line(from, lines);
        let (b, rb) = closed_line(to, lines);
        (a, b, ra, rb)
    };
    set_marker(anchor, "from", lines.axis, a, reset_a);
    set_marker(anchor, "to", lines.axis, b, reset_b);
    true
}

/// A move-only anchor: its `from` follows its cell, its `to` (if any) kept as far from it
/// as it was, by the lines' sizes before and after (measured: Excel keeps its size).
fn moved(anchor: &mut Owned, lines: &Lines, sizes: Option<&(Sizes, Sizes)>) {
    let Some(from) = marker_line(anchor, "from", lines) else {
        return;
    };
    let (a, reset) = closed_line(from, lines);
    let from_offset = offset(anchor, "from", lines.axis);
    set_marker(anchor, "from", lines.axis, a, reset);
    let Some(to) = marker_line(anchor, "to", lines) else {
        return;
    };
    let (Some((old, new)), Some(to_offset)) = (sizes, offset(anchor, "to", lines.axis)) else {
        let b = i64::from(to) + i64::from(a) - i64::from(from);
        let b = u32::try_from(b.max(1)).unwrap_or(1).min(lines.axis.limit());
        set_marker(anchor, "to", lines.axis, b, false);
        return;
    };
    let from_offset = if reset { 0 } else { from_offset.unwrap_or(0) };
    let size = old.at(to, to_offset) - old.at(from, from_offset);
    let (b, rest) = new.place(new.at(a, from_offset) + size, lines.axis.limit());
    set_marker(anchor, "to", lines.axis, b, false);
    if let Some(m) = anchor
        .child("to")
        .and_then(|m| m.child(&format!("{}Off", axis_name(lines.axis))))
    {
        m.set_text(&rest.to_string());
    }
}

/// A marker's offset along the axis, in EMUs.
fn offset(anchor: &mut Owned, marker: &str, axis: Line) -> Option<i64> {
    let m = anchor.child(marker)?;
    m.child(&format!("{}Off", axis_name(axis)))?.text().trim().parse().ok()
}

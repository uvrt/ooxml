//! Owns: a table's look as pptx-agent 0.1's `Table` and `TableCell` set it: its style id
//! ([`set_style_id`], `write_style_id`), its Table Design flags ([`set_flags`],
//! `write_flags`), and its cells' fill and borders ([`format_cells`]: `TableCell.fill` and
//! `set_border`, a shared edge styled on both cells).
//!
//! Must not: find a style by name (the deck's `table_styles`), parse a colour, or stamp ids.

use super::edges::Axis;
use super::FLAGS;
use ooxml_drawingml::shape_props::{set_fill_in, set_line, Fill, Outline};
use ooxml_schema::orders::local as schema;
use ooxml_xml::owned::Owned;

/// `a:tblPr`'s attributes in the schema's order (`CT_TableProperties`).
const PROPERTY_ORDER: [&str; 7] = [
    "rtl", "firstRow", "firstCol", "lastRow", "lastCol", "bandRow", "bandCol",
];

/// A cell's edge, as `format_cells` names one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// `a:lnT`.
    Top,
    /// `a:lnB`.
    Bottom,
    /// `a:lnL`.
    Left,
    /// `a:lnR`.
    Right,
}

impl Side {
    /// Whether its edges lie between rows or between columns.
    #[must_use]
    pub fn axis(self) -> Axis {
        match self {
            Side::Top | Side::Bottom => Axis::Rows,
            Side::Left | Side::Right => Axis::Columns,
        }
    }

    /// Its `a:tcPr` line element.
    fn tag(self) -> &'static str {
        match self {
            Side::Top => "lnT",
            Side::Bottom => "lnB",
            Side::Left => "lnL",
            Side::Right => "lnR",
        }
    }

    /// The neighbour's cell (row and column steps) and the edge it shares (0.1's `_neighbour`).
    fn across(self) -> (isize, isize, Side) {
        match self {
            Side::Left => (0, -1, Side::Right),
            Side::Right => (0, 1, Side::Left),
            Side::Top => (-1, 0, Side::Bottom),
            Side::Bottom => (1, 0, Side::Top),
        }
    }
}

/// One border `format_cells` sets: its edge, width (EMU) and colour (unchanged where `None`).
#[derive(Debug, Clone, PartialEq)]
pub struct Border {
    /// The edge.
    pub side: Side,
    /// The line.
    pub line: Outline,
}

/// `table`'s (an `a:tbl`'s, opened) `a:tblPr` made where it has none (0.1's `_properties`).
fn properties(table: &mut Owned) -> &mut Owned {
    let like = table.name().clone();
    table.child_or_insert("tblPr", Some(schema::TABLE), || Owned::like(&like, "tblPr"))
}

/// `table` with `a:tableStyleId` `id`, where the schema puts it; an inline `a:tableStyle`,
/// its alternative, goes (0.1's `write_style_id`).
pub fn set_style_id(table: &mut Owned, id: &str) {
    let like = table.name().clone();
    let properties = properties(table);
    while let Some(at) = properties
        .elements()
        .into_iter()
        .find(|(_, name)| name == "tableStyle" || name == "tableStyleId")
        .map(|(at, _)| at)
    {
        properties.remove(at);
    }
    properties.insert_ordered(
        Some(schema::TABLE_PROPERTIES),
        Owned::like(&like, "tableStyleId").with_text(id),
    );
}

/// `table` with the Table Design flags `changes` names (`first_row`...) on or off, the others
/// as they are (0.1's `write_flags`): a flag that is on is `"1"`, one that is off goes, and
/// `a:tblPr`'s attributes come in the schema's order, any other after them. (0.1 also puts a
/// namespaced attribute after them; one stays first here -- `a:tblPr` has none in practice.)
pub fn set_flags(table: &mut Owned, changes: &[(&str, bool)]) {
    // the attributes without a namespace, as they were
    let plain: Vec<(String, String)> = table
        .read_child("tblPr")
        .map(|p| {
            p.attributes()
                .iter()
                .filter(|a| a.name.namespace().is_none())
                .map(|a| (a.name.local().to_owned(), a.value.to_string()))
                .collect()
        })
        .unwrap_or_default();
    let properties = properties(table);
    let mut on: Vec<&str> = FLAGS
        .iter()
        .filter(|(_, attribute)| matches!(properties.attr(attribute), Some("1" | "true")))
        .map(|(_, attribute)| *attribute)
        .collect();
    for (flag, value) in changes {
        let Some((_, attribute)) = FLAGS.iter().find(|(name, _)| name == flag) else {
            continue;
        };
        on.retain(|a| a != attribute);
        if *value {
            on.push(attribute);
        }
    }
    let flagged: Vec<&str> = FLAGS.iter().map(|(_, attribute)| *attribute).collect();
    let rtl = properties.attr("rtl").map(str::to_owned);
    let others: Vec<(String, String)> = plain
        .into_iter()
        .filter(|(name, _)| !PROPERTY_ORDER.contains(&name.as_str()) && !flagged.contains(&name.as_str()))
        .collect();
    for name in PROPERTY_ORDER
        .iter()
        .copied()
        .chain(others.iter().map(|(n, _)| n.as_str()))
    {
        properties.remove_attr(name);
    }
    for name in PROPERTY_ORDER {
        if on.contains(&name) {
            properties.set_attr(name, "1");
        } else if name == "rtl" {
            if let Some(value) = &rtl {
                properties.set_attr(name, value);
            }
        }
    }
    for (name, value) in &others {
        properties.set_attr(name, value);
    }
}

/// `table` with each cell of `cells` (row, column; row by row) given `fill`, then each of
/// `borders` -- with the neighbour's matching edge styled too, so the edge looks the same
/// whichever copy PowerPoint draws (0.1's `_format_cells`: `cell.fill`, `set_border` shared).
pub fn format_cells(table: &mut Owned, cells: &[(usize, usize)], fill: Option<&Fill>, borders: &[Border]) {
    let rows = table.places("tr").len();
    let columns = table.child("tblGrid").map_or(0, |grid| grid.places("gridCol").len());
    for &(row, column) in cells {
        if let Some(fill) = fill {
            with_cell_properties(table, row, column, |tc_pr, a| {
                set_fill_in(tc_pr, a, fill, schema::TABLE_CELL_PROPERTIES);
            });
        }
        for border in borders {
            let mut targets = vec![(row, column, border.side)];
            let (dr, dc, opposite) = border.side.across();
            let (r, c) = (row.checked_add_signed(dr), column.checked_add_signed(dc));
            if let (Some(r), Some(c)) = (r, c) {
                if r < rows && c < columns {
                    targets.push((r, c, opposite));
                }
            }
            for (r, c, side) in targets {
                with_cell_properties(table, r, c, |tc_pr, a| {
                    set_line(tc_pr, a, side.tag(), schema::TABLE_CELL_PROPERTIES, &border.line);
                });
            }
        }
    }
}

/// The cell at `row`, `column` (its own `a:tc`, spanned or not) with `change` made to its
/// `a:tcPr`, made where it has none.
fn with_cell_properties(
    table: &mut Owned,
    row: usize,
    column: usize,
    change: impl FnOnce(&mut Owned, &ooxml_xml::Name),
) {
    let Some(row_at) = table.places("tr").get(row).copied() else {
        return;
    };
    let Some(tr) = table.at(row_at) else { return };
    let Some(cell_at) = tr.places("tc").get(column).copied() else {
        return;
    };
    let Some(tc) = tr.at(cell_at) else { return };
    let like = tc.name().clone();
    let tc_pr = tc.sub(&like, "tcPr", Some(schema::TABLE_CELL));
    change(tc_pr, &like);
}

#[cfg(test)]
mod tests;

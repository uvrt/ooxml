//! Owns: a table's look as pptx-agent 0.1's `Table` and `TableCell` set it: its style id
//! ([`set_style_id`], `write_style_id`), its Table Design flags ([`set_flags`],
//! `write_flags`), and its cells' fill and borders ([`format_cells`]: `TableCell.fill`, and a line
//! on every cell that states its edge, [`super::edges`]).
//!
//! Must not: find a style by name (the deck's `table_styles`), parse a colour, or stamp ids.

use super::edges::{Axis, Lines, Place};
use super::structure::tc;
use super::FLAGS;
use crate::table_styles::is_guid;
use ooxml_drawingml::shape_props::{
    fill_of, line_fill, put_line_fill, set_fill_in, set_line, Fill, Outline, OutlineColour,
};
use ooxml_schema::orders::local as schema;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{child, local};
use ooxml_xml::{Element, QName};
use std::sync::Arc;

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
    /// Every side.
    pub const ALL: [Side; 4] = [Side::Top, Side::Bottom, Side::Left, Side::Right];

    /// Whether its edges lie between rows or between columns.
    #[must_use]
    pub fn axis(self) -> Axis {
        match self {
            Side::Top | Side::Bottom => Axis::Rows,
            Side::Left | Side::Right => Axis::Columns,
        }
    }

    /// Its name, as `format_cells` takes it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Side::Top => "top",
            Side::Bottom => "bottom",
            Side::Left => "left",
            Side::Right => "right",
        }
    }

    /// Its `a:tcPr` line element.
    #[must_use]
    pub fn tag(self) -> &'static str {
        match self {
            Side::Top => "lnT",
            Side::Bottom => "lnB",
            Side::Left => "lnL",
            Side::Right => "lnR",
        }
    }
}

/// One border `format_cells` sets: its edge, width (EMU) and colour (unchanged where `None`).
#[derive(Debug, Clone, PartialEq)]
pub struct Border {
    /// The edge.
    pub side: Side,
    /// The line; `None`: no cell states one there, and the table style's shows.
    pub line: Option<Outline>,
    /// The colour a line without one gets where the edge has no colour yet: a line that states no
    /// fill is not drawn (measured, decision table-lines-2026-12-29).
    pub bare: Option<OutlineColour>,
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

/// Whether `table` has an `a:tableStyleId` that is no `{GUID}`, as an empty one: PowerPoint does not
/// open the file (`table-plain.json`).
#[must_use]
pub fn has_broken_style_id(table: &Element) -> bool {
    let id = child(table, "tblPr").and_then(|p| child(p, "tableStyleId"));
    id.is_some_and(|id| !is_guid(id.text_content().trim()))
}

/// `table` without a [broken](has_broken_style_id) `a:tableStyleId`; whether it had one.
pub fn drop_broken_style_id(table: &mut Owned) -> bool {
    let broken = has_broken_style_id(&table.clone().close());
    if broken {
        if let Some(properties) = table.child("tblPr") {
            for at in properties.places("tableStyleId").into_iter().rev() {
                properties.remove(at);
            }
        }
    }
    broken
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

/// `table` with each cell of `cells` (row, column; row by row) given `fill`, and each of
/// `borders` drawn along its whole edge: written, as PowerPoint writes one, on every cell that
/// states the edge ([`Lines::stated_by`]), never on a cell that a merge covers.
///
/// A cell of a merge stands for the merge: named alone, whichever of its cells it is, and among
/// others where the merge ends at that cell (the line below a row passes by a cell that is merged
/// on into the next row).
///
/// What goes back to the table style ([`Fill::Inherit`], a border without a line) is taken off: a line
/// off every cell beside the edge, a covered one too. A cell that has none of it is left as it is.
pub fn format_cells(table: &mut Owned, cells: &[(usize, usize)], fill: Option<&Fill>, borders: &[Border]) {
    let lines = Lines::of(&table.clone().close());
    let mut regions = cells.iter().map(|cell| lines.region(*cell));
    let first = regions.next();
    let alone = first.is_some() && regions.all(|r| Some(r) == first);
    for &(row, column) in cells {
        if let Some(fill) = fill.filter(|fill| **fill != Fill::Inherit || states_fill(table, (row, column))) {
            with_cell_properties(table, row, column, |tc_pr, a| {
                set_fill_in(tc_pr, a, fill, schema::TABLE_CELL_PROPERTIES);
            });
        }
        let region = lines.region((row, column));
        for border in borders {
            let ends = match border.side {
                Side::Top => row == region.top,
                Side::Bottom => row == region.bottom,
                Side::Left => column == region.left,
                Side::Right => column == region.right,
            };
            if alone || ends {
                for segment in lines.edge(region, border.side) {
                    match &border.line {
                        Some(line) => set_border(table, &lines.stated_by(segment), line, border.bare.as_ref()),
                        None => {
                            for place in lines.written_at(segment) {
                                put_line(table, place, None);
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Whether the cell at `row`, `column` states a fill, also none.
fn states_fill(table: &mut Owned, cell: (usize, usize)) -> bool {
    let properties = tc(table, cell).and_then(|tc| tc.read_child("tcPr").map(|p| fill_of(&p).is_some()));
    properties == Some(true)
}

/// The line of one edge, stated at `places`, changed by `given`: where that gives no colour
/// and a place has none, the colour the edge has elsewhere, else `bare` ([`Border::bare`]).
fn set_border(table: &mut Owned, places: &[Place], given: &Outline, bare_colour: Option<&OutlineColour>) {
    let has = |table: &mut Owned, place: Place| {
        let line = stated(table, place)?;
        line_fill(&line)
            .filter(|f| local(f) != "noFill")
            .map(|f| Element::clone(f))
    };
    let known = match given.colour {
        None => places.iter().find_map(|place| has(table, *place)),
        Some(_) => None,
    };
    for &place in places {
        let bare = given.colour.is_none() && has(table, place).is_none();
        let mut line = given.clone();
        if bare && known.is_none() {
            line.colour = bare_colour.cloned();
        }
        let ((row, column), side) = place;
        with_cell_properties(table, row, column, |tc_pr, a| {
            set_line(tc_pr, a, side.tag(), schema::TABLE_CELL_PROPERTIES, &line);
            if let (true, Some(fill), Some(line)) = (bare, &known, tc_pr.child(side.tag())) {
                put_line_fill(line, Owned::open(fill));
            }
        });
    }
}

/// The line stated at `place`.
fn stated(table: &mut Owned, ((row, column), side): Place) -> Option<Element> {
    let properties = tc(table, (row, column))?.read_child("tcPr")?;
    child(&properties, side.tag()).cloned()
}

/// `line`, as another side or cell states it, stated at `place` in place of what is there; none:
/// what is there goes. Nothing is written where it is there already.
pub(super) fn put_line(table: &mut Owned, place: Place, line: Option<&Element>) {
    let ((row, column), side) = place;
    let there = stated(table, place);
    let new = line.map(|line| {
        let name = line.name();
        Element::new(
            Arc::new(QName::new(name.prefix(), side.tag(), name.namespace())),
            line.namespaces().to_vec(),
            line.attributes().to_vec(),
            line.children().iter().cloned().collect(),
        )
    });
    if there.as_ref().map(Element::write) == new.as_ref().map(Element::write) {
        return;
    }
    with_cell_properties(table, row, column, |tc_pr, _| {
        while let Some(at) = tc_pr.place(side.tag()) {
            tc_pr.remove(at);
        }
        if let Some(new) = &new {
            tc_pr.insert_ordered(Some(schema::TABLE_CELL_PROPERTIES), Owned::open(new));
        }
    });
}

/// The cell at `row`, `column` (its own `a:tc`, spanned or not) with `change` made to its
/// `a:tcPr`, made where it has none.
fn with_cell_properties(
    table: &mut Owned,
    row: usize,
    column: usize,
    change: impl FnOnce(&mut Owned, &ooxml_xml::Name),
) {
    let Some(tc) = tc(table, (row, column)) else { return };
    let like = tc.name().clone();
    let tc_pr = tc.sub(&like, "tcPr", Some(schema::TABLE_CELL));
    change(tc_pr, &like);
}

#[cfg(test)]
mod tests;

//! Owns: the restructured sheet's tables ([`plan`], then [`Plan::write`]): each table's range
//! moved, grown or shrunk with its autofilter; columns put in where columns go in inside a
//! table (`Column1`, the first free such name, its header cell written) and taken out where
//! they are deleted; a table every row or column of which is deleted gone; the calculated
//! columns filled in rows put in inside a table; the refusals tables give.
//!
//! Measured (crates/ooxml-oracle/excel/observations/structure-excel.json):
//! - rows inserted at a table's first data row grow it, and so does a reference that is
//!   exactly its data rows (`B11:B14`): [`Lines::bodies`];
//! - deleting every data row (not the header) keeps the first one, emptied: the others go;
//! - deleting a table's header row alone is refused: Excel leaves the sheet as it was;
//! - a column put in inside a table is a new table column; Excel for Mac in a Dutch
//!   interface named it `Kolom1`, and an English one names it `Column1`, which this writes
//!   (decision xlsx-restructure-table-column-name-2026-12-11);
//! - a structured reference to a deleted column, or to a table that is gone, reads `#REF!`.
//!
//! - a move takes no line out of a table nor puts one into it (Excel refuses: `table_split`),
//!   but for its data rows moved among themselves, rows moved into its data rows (it grows
//!   as for an insert) and its columns moved among themselves: they are reordered, ids and
//!   names kept, its range the same.
//!
//! A table with a totals row the change reaches is refused (`not_measured`).
//!
//! Must not: give a cell's value in a message.

use super::lines::{Line, Lines, Move};
use super::refs::Refs;
use super::sheet::Ctx;
use super::{refused, Tally};
use crate::address::{Area, Cell};
use crate::book::{decode_xstring, fold_name, SheetEntry};
use crate::items::is;
use crate::manage::Refused;
use crate::{SheetsError, Workbook};
use ooxml_base::pystr::casefold;
use ooxml_opc::release::release;
use ooxml_opc::Package;
use ooxml_xml::owned::Owned;
use ooxml_xml::Element;
use std::collections::BTreeSet;
use std::sync::Arc;

const NS_R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// One table of the sheet, as read.
#[derive(Debug, Clone)]
struct Table {
    part: String,
    rel: String,
    name: String,
    area: Area,
    header: u32,
    /// Its columns' names, in order, and their calculated formulas.
    columns: Vec<(String, Option<String>)>,
}

/// What happens to the sheet's tables.
#[derive(Debug, Default)]
pub(super) struct Plan {
    tables: Vec<Table>,
    /// The table parts of the sheet.
    pub parts: Vec<String>,
    /// Table cells emptied in place (new coordinates): a table's kept first data row.
    clear: Vec<Area>,
    /// The table parts whose columns a move reorders: their ranges stay.
    reordered: Vec<String>,
}

/// The sheet's tables read and the change checked against them; `lines` adjusted where a
/// delete takes every data row of a table (its first is kept), `refs` told which tables
/// and columns go.
///
/// # Errors
/// `table_header_row`, `not_measured`, or a part that cannot be read.
pub(super) fn plan(book: &Workbook, entry: &SheetEntry, part: &str, lines: &mut Lines) -> Result<Plan, Refused> {
    let package = book.package();
    let mut plan = Plan::default();
    for rel in package.relationships(part)?.iter() {
        let Some(target) = rel
            .target_part
            .as_deref()
            .filter(|t| !rel.external && package.has_part(t))
        else {
            continue;
        };
        if !rel.rel_type.ends_with("/table") {
            continue;
        }
        let Some(tree) = package.tree(target)? else { continue };
        let Some((table, totals)) = read(tree.root(), target, &rel.id) else {
            continue;
        };
        let area = table.area;
        let (a, b) = along(lines.axis, area);
        if let Some(m) = lines.moved.filter(|m| m.moves()) {
            moved_over(&table, m, lines.axis, entry, &mut plan)?;
        }
        if totals && reached(lines, a, b) {
            return Err(refused(
                "not_measured",
                format!(
                    "the table {} has a totals row, whose restructuring is not measured",
                    table.name
                ),
                entry,
            ));
        }
        if lines.axis == Line::Row && !lines.insert {
            let header_gone = table.header > 0 && lines.deleted(a);
            let body = a + table.header..=b;
            if header_gone && !(a..=b).all(|n| lines.deleted(n)) {
                return Err(refused(
                    "table_header_row",
                    format!(
                        "row {a} is the header row of the table {}: Excel deletes it only with the whole table; delete \
                         its data rows, or every row of it",
                        table.name
                    ),
                    entry,
                ));
            }
            if !header_gone && !body.is_empty() && body.clone().all(|n| lines.deleted(n)) {
                let first = *body.start();
                keep_line(lines, first);
                plan.clear.push(Area {
                    first: Cell {
                        row: first,
                        column: area.first.column,
                    },
                    last: Cell {
                        row: first,
                        column: area.last.column,
                    },
                });
            }
        }
        if lines.axis == Line::Row && (lines.insert || lines.moved.is_some()) && table.header > 0 && b > a {
            lines.bodies.push(Area {
                first: Cell {
                    row: a + table.header,
                    ..area.first
                },
                last: area.last,
            });
        }
        plan.parts.push(target.to_owned());
        plan.tables.push(table);
    }
    for area in &mut plan.clear {
        let row = lines.line(area.first.row).unwrap_or(area.first.row);
        area.first.row = row;
        area.last.row = row;
    }
    Ok(plan)
}

/// Whether the change reaches the lines `a..=b` of a table.
fn reached(lines: &Lines, a: u32, b: u32) -> bool {
    (a..=b).any(|n| lines.deleted(n))
        || lines.inside(a, b)
        || (lines.insert && lines.first() == a)
        || lines
            .moved
            .is_some_and(|m| (m.first <= b && a <= m.last) || (a..=b + 1).contains(&m.before))
}

/// A move checked against `table`: refused where it parts it; a table whose columns it
/// reorders noted in `plan`.
fn moved_over(table: &Table, m: Move, axis: Line, entry: &SheetEntry, plan: &mut Plan) -> Result<(), Refused> {
    let (a, b) = along(axis, table.area);
    if move_cuts(m, axis, a, b, table.header) {
        let (lines, among) = match axis {
            Line::Row => ("rows", "data rows within its data rows"),
            Line::Column => ("columns", "columns within its columns"),
        };
        return Err(refused(
            "table_split",
            format!(
                "the move takes {lines} out of or into the table {} ({}), which Excel refuses: move all of the \
                 table, or {among}",
                table.name,
                table.area.reference().unwrap_or_default(),
            ),
            entry,
        ));
    }
    if axis == Line::Column && !(m.first <= a && b <= m.last) && m.first <= b && a <= m.last {
        plan.reordered.push(table.part.clone());
    }
    Ok(())
}

/// Whether a move parts the table over `a..=b` (its lines along the axis) as Excel refuses
/// to (measured, plan_move_* cases): lines taken out of it or put into it, but for its data
/// rows moved among themselves, rows moved into its data rows (it grows), and its columns
/// moved among themselves (they are reordered). A header row moves only with the table.
fn move_cuts(m: Move, axis: Line, a: u32, b: u32, header: u32) -> bool {
    if m.first <= a && b <= m.last {
        return false;
    }
    let takes = m.first <= b && a <= m.last;
    let lands = a < m.before && m.before <= b;
    match axis {
        Line::Column if takes => !(a <= m.first && m.last <= b && (a..=b).contains(&m.before)),
        Line::Column => lands,
        Line::Row if takes => {
            let body = a + header;
            !(body <= m.first && m.last <= b && (body..=b).contains(&m.before))
        }
        Line::Row => false,
    }
}

/// A table part's table, and whether it has a totals row.
fn read(root: &Element, target: &str, rel: &str) -> Option<(Table, bool)> {
    let area = root.attribute(None, "ref").and_then(|r| Area::parse_lenient(r).ok())?;
    let count = |name: &str, default: u32| {
        root.attribute(None, name)
            .and_then(|v| v.parse().ok())
            .unwrap_or(default)
    };
    let name = decode_xstring(
        root.attribute(None, "displayName")
            .or(root.attribute(None, "name"))
            .unwrap_or_default(),
    );
    let columns = root
        .child_elements()
        .filter(|e| is(e, "tableColumns"))
        .flat_map(|c| c.child_elements())
        .filter(|c| is(c, "tableColumn"))
        .map(|c| {
            let formula = c
                .child_elements()
                .find(|f| is(f, "calculatedColumnFormula"))
                .and_then(|f| crate::items::leading_text(f));
            (decode_xstring(c.attribute(None, "name").unwrap_or_default()), formula)
        })
        .collect();
    let table = Table {
        part: target.to_owned(),
        rel: rel.to_owned(),
        name,
        area,
        header: count("headerRowCount", 1),
        columns,
    };
    Some((table, count("totalsRowCount", 0) > 0))
}

/// A table's own calculated column formulas rewritten.
fn own_formulas(table: &Table, root: &mut Owned, ctx: &Ctx<'_>, tally: &mut Tally) {
    let Some(columns) = root.child("tableColumns") else {
        return;
    };
    for place in columns.places("tableColumn") {
        let Some(column) = columns.at(place) else { continue };
        let Some(formula) = column.child("calculatedColumnFormula") else {
            continue;
        };
        let text = formula.text();
        let address = format!("t:{}[{}]", table.name, "calculated");
        if let Some(new) = tally.formula(ctx.refs, &text, true, &address) {
            formula.set_text(&new);
        }
    }
}

/// The sheet's `tableParts` without the relationships `gone` (and gone when none is left).
fn drop_parts(root: &mut Owned, gone: &[String]) {
    let Some(place) = root.place("tableParts") else { return };
    let Some(holder) = root.at(place) else { return };
    for at in holder.places("tablePart").into_iter().rev() {
        let id = holder
            .read(at)
            .and_then(|e| e.attribute(Some(NS_R), "id").map(str::to_owned));
        if id.is_some_and(|id| gone.contains(&id)) {
            holder.remove(at);
        }
    }
    let left = holder.places("tablePart").len();
    holder.set_attr("count", &left.to_string());
    if left == 0 {
        root.remove(place);
    }
}

/// `lines` with line `n` taken out of its deleted block.
fn keep_line(lines: &mut Lines, n: u32) {
    let mut blocks = Vec::new();
    for &(a, b) in &lines.blocks {
        if (a..=b).contains(&n) {
            if a < n {
                blocks.push((a, n - 1));
            }
            if n < b {
                blocks.push((n + 1, b));
            }
        } else {
            blocks.push((a, b));
        }
    }
    lines.blocks = blocks;
}

fn along(axis: Line, area: Area) -> (u32, u32) {
    match axis {
        Line::Row => (area.first.row, area.last.row),
        Line::Column => (area.first.column, area.last.column),
    }
}

impl Plan {
    /// Tell `refs` which tables, and which tables' columns, go.
    pub(super) fn gone(&self, refs: &mut Refs<'_>) {
        for table in &self.tables {
            if refs.lines.axis == Line::Row {
                let (a, b) = along(Line::Row, table.area);
                if (a..=b).all(|n| refs.lines.deleted(n)) {
                    refs.gone_tables.insert(fold_name(&table.name));
                }
                continue;
            }
            let gone: BTreeSet<String> = table
                .columns
                .iter()
                .enumerate()
                .filter(|(i, _)| refs.lines.deleted(table.area.first.column + *i as u32))
                .map(|(_, (name, _))| casefold(name))
                .collect();
            if gone.len() == table.columns.len() {
                refs.gone_tables.insert(fold_name(&table.name));
            } else if !gone.is_empty() {
                refs.gone_columns.insert(fold_name(&table.name), gone);
            }
        }
    }

    /// The tables written anew in `package` (the sheet `part` already rewritten).
    ///
    /// # Errors
    /// A part that cannot be read.
    pub(super) fn write(
        &self,
        mut package: Package,
        part: &str,
        ctx: &Ctx<'_>,
        tally: &mut Tally,
    ) -> Result<Package, SheetsError> {
        let mut gone = Vec::new();
        let mut cells: Vec<(Cell, Owned)> = Vec::new();
        let like = package.tree(part)?.map(|t| Arc::clone(t.root().name()));
        for table in &self.tables {
            let area = if self.reordered.contains(&table.part) {
                Some(table.area)
            } else {
                ctx.area(table.area)
            };
            let Some(area) = area else {
                gone.push(table.rel.clone());
                tally.removed("tables");
                continue;
            };
            let Some(tree) = package.tree(&table.part)? else {
                continue;
            };
            let mut root = Owned::open(tree.root());
            let reference = area.reference().unwrap_or_default();
            root.set_attr("ref", &reference);
            if let Some(filter) = root.child("autoFilter") {
                filter.set_attr("ref", &reference);
            }
            let names = columns(table, &mut root, ctx, tally);
            for (column, name) in names {
                if let Some(like) = &like {
                    let at = Cell {
                        row: area.first.row,
                        column,
                    };
                    let cell = Owned::like(like, "c")
                        .with_attr("r", &super::a1(at))
                        .with_attr("t", "inlineStr")
                        .with(Owned::like(like, "is").with(Owned::like(like, "t").with_text(&name)));
                    cells.push((at, cell));
                }
            }
            if let Some(like) = &like {
                cells.extend(calculated(table, area, ctx, like));
            }
            own_formulas(table, &mut root, ctx, tally);
            package = package.with_tree(&table.part, tree.with_root(Arc::new(root.close())))?;
        }
        if gone.is_empty() && cells.is_empty() && self.clear.is_empty() {
            return Ok(package);
        }
        let Some(tree) = package.tree(part)? else {
            return Ok(package);
        };
        let mut root = Owned::open(tree.root());
        if let Some(data) = root.child("sheetData") {
            for area in &self.clear {
                clear(data, *area);
            }
            for (at, cell) in cells {
                put_cell(data, at, cell);
            }
        }
        if !gone.is_empty() {
            drop_parts(&mut root, &gone);
        }
        package = package.with_tree(part, tree.with_root(Arc::new(root.close())))?;
        if !gone.is_empty() {
            package = release(&package, part, &gone)?.package;
        }
        Ok(package)
    }
}

/// A table's columns where columns change: deleted ones taken out, new ones put in (each
/// named and given the next id); the new columns' sheet columns and names.
fn columns(table: &Table, root: &mut Owned, ctx: &Ctx<'_>, tally: &mut Tally) -> Vec<(u32, String)> {
    let lines = ctx.lines;
    if lines.axis != Line::Column {
        return Vec::new();
    }
    let Some(holder) = root.child("tableColumns") else {
        return Vec::new();
    };
    let places = holder.places("tableColumn");
    let mut next_id = places
        .iter()
        .filter_map(|p| holder.read(*p))
        .filter_map(|e| e.attribute(None, "id").and_then(|v| v.parse::<u32>().ok()))
        .max()
        .unwrap_or(0);
    let mut new = Vec::new();
    if lines.moved.is_some() {
        // measured (plan_move_column_M_before_L): the columns go with their cells, their ids
        // and names kept
        let mut moved: Vec<(u32, Owned)> = places
            .iter()
            .enumerate()
            .rev()
            .filter_map(|(i, p)| {
                let n = table.area.first.column + i as u32;
                Some((lines.line(n).unwrap_or(n), holder.remove(*p)?))
            })
            .collect();
        moved.sort_by_key(|(n, _)| *n);
        let at = places.first().copied().unwrap_or(0);
        for (i, (_, column)) in moved.into_iter().enumerate() {
            holder.insert(at + i, column);
        }
    } else if lines.insert {
        let at = lines.first();
        if lines.inside(table.area.first.column, table.area.last.column) {
            let place = places
                .get((at - table.area.first.column) as usize)
                .copied()
                .unwrap_or(holder.len());
            let mut taken: BTreeSet<String> = table.columns.iter().map(|(n, _)| casefold(n)).collect();
            let like = places
                .first()
                .and_then(|p| holder.read(*p))
                .map(|e| Arc::clone(e.name()));
            for i in 0..lines.count() {
                let name = (1..)
                    .map(|k| format!("Column{k}"))
                    .find(|n| !taken.contains(&casefold(n)))
                    .unwrap_or_default();
                taken.insert(casefold(&name));
                next_id += 1;
                if let Some(like) = &like {
                    let column = Owned::like(like, "tableColumn")
                        .with_attr("id", &next_id.to_string())
                        .with_attr("name", &name);
                    holder.insert(place + i as usize, column);
                }
                new.push((at + i, name));
            }
        }
    } else {
        for (i, place) in places.iter().enumerate().rev() {
            if lines.deleted(table.area.first.column + i as u32) {
                holder.remove(*place);
                tally.removed("table_columns");
            }
        }
    }
    let left = holder.places("tableColumn").len();
    holder.set_attr("count", &left.to_string());
    new
}

/// The calculated columns' formulas in the rows put in inside `table` (now at `area`).
fn calculated(table: &Table, area: Area, ctx: &Ctx<'_>, like: &ooxml_xml::Name) -> Vec<(Cell, Owned)> {
    let lines = ctx.lines;
    if !(lines.insert && lines.axis == Line::Row) {
        return Vec::new();
    }
    let at = lines.first();
    let first_data = table.area.first.row + table.header;
    if at < first_data || at > table.area.last.row {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (i, (_, formula)) in table.columns.iter().enumerate() {
        let Some(formula) = formula else { continue };
        for row in at..at + lines.count() {
            let cell = Cell {
                row,
                column: area.first.column + i as u32,
            };
            let made = Owned::like(like, "c")
                .with_attr("r", &super::a1(cell))
                .with(Owned::like(like, "f").with_text(formula));
            out.push((cell, made));
        }
    }
    out
}

/// The row of `data` numbered `row`, made where there is none (rows kept in order).
fn row_of(data: &mut Owned, row: u32) -> Option<&mut Owned> {
    let places = data.places("row");
    let number = |data: &Owned, p: usize| {
        data.read(p)
            .and_then(|e| e.attribute(None, "r").and_then(|r| r.parse::<u32>().ok()))
            .unwrap_or(0)
    };
    let found = places.partition_point(|&p| number(data, p) < row);
    let at = places.get(found).copied();
    if let Some(p) = at.filter(|&p| number(data, p) == row) {
        return data.at(p);
    }
    let like = Arc::clone(data.name());
    let made = Owned::like(&like, "row").with_attr("r", &row.to_string());
    Some(data.put(at.unwrap_or(usize::MAX), made))
}

/// `cell` put at `at` in `data` (replacing one there), cells kept in order.
fn put_cell(data: &mut Owned, at: Cell, cell: Owned) {
    let Some(row) = row_of(data, at.row) else { return };
    let places = row.places("c");
    let column = |row: &Owned, p: usize| {
        row.read(p)
            .and_then(|e| Cell::parse(e.attribute(None, "r")?).ok())
            .map_or(0, |c| c.column)
    };
    let found = places.partition_point(|&p| column(row, p) < at.column);
    match places.get(found).copied() {
        Some(p) if column(row, p) == at.column => {
            let style = row.read(p).and_then(|e| e.attribute(None, "s").map(str::to_owned));
            row.remove(p);
            let mut cell = cell;
            if let Some(s) = style {
                cell.set_attr("s", &s);
            }
            row.insert(p, cell);
        }
        Some(p) => row.insert(p, cell),
        None => row.push(cell),
    }
    if row.attr("spans").is_some() {
        row.remove_attr("spans");
    }
}

/// The cells of `area` (one row) emptied: values and formulas gone, styles kept.
fn clear(data: &mut Owned, area: Area) {
    let Some(row) = row_of(data, area.first.row) else {
        return;
    };
    for place in row.places("c") {
        let Some(cell) = row.at(place) else { continue };
        let inside = cell
            .attr("r")
            .and_then(|r| Cell::parse(r).ok())
            .is_some_and(|c| (area.first.column..=area.last.column).contains(&c.column));
        if !inside {
            continue;
        }
        for child in cell.elements().into_iter().rev() {
            cell.remove(child.0);
        }
        cell.remove_attr("t");
    }
}

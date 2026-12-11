//! Owns: the restructured worksheet's own part rewritten through its [`Lines`]: its rows and
//! cells renumbered (deleted ones gone, inserted ones taking the format of the line before),
//! its formulas rewritten (a shared formula group kept shared where its members still read
//! alike, else each member given its own text; an array formula's area moved), the column
//! widths, merged areas, conditional formats and data validations (their `x14` forms too),
//! hyperlinks, autofilter, dimension, a frozen pane's top left cell and page breaks.
//!
//! A rule's formula reads relative to the first cell of its range: it is rewritten as the
//! formula of the cell that becomes the range's first (measured,
//! crates/ooxml-oracle/excel/observations/structure-excel.json).
//!
//! Must not: give a cell's value or a formula's text in a message.

use super::lines::{Line, Lines};
use super::refs::{Refs, REF};
use super::Tally;
use crate::address::{Area, Cell};
use crate::formula::shift;
use crate::items::is;
use ooxml_xml::owned::Owned;
use ooxml_xml::{Element, Node};
use std::collections::BTreeMap;
use std::sync::Arc;

/// What a sheet's rewriting works with.
pub(super) struct Ctx<'a> {
    pub lines: &'a Lines,
    pub refs: &'a Refs<'a>,
    /// The sheet as an address prefix (`Grid!`, `'Q3 sales'!`).
    pub prefix: String,
}

impl Ctx<'_> {
    pub fn cell(&self, cell: Cell) -> Option<Cell> {
        match self.lines.axis {
            Line::Row => self.lines.line(cell.row).map(|row| Cell { row, ..cell }),
            Line::Column => self.lines.line(cell.column).map(|column| Cell { column, ..cell }),
        }
    }

    pub fn area(&self, area: Area) -> Option<Area> {
        let (a, b) = self.along(area);
        let cross = match self.lines.axis {
            Line::Row => (area.first.column, area.last.column),
            Line::Column => (area.first.row, area.last.row),
        };
        let (a, b) = self.lines.span_across(a, b, Some(cross))?;
        Some(match self.lines.axis {
            Line::Row => Area {
                first: Cell { row: a, ..area.first },
                last: Cell { row: b, ..area.last },
            },
            Line::Column => Area {
                first: Cell {
                    column: a,
                    ..area.first
                },
                last: Cell { column: b, ..area.last },
            },
        })
    }

    pub fn along(&self, area: Area) -> (u32, u32) {
        match self.lines.axis {
            Line::Row => (area.first.row, area.last.row),
            Line::Column => (area.first.column, area.last.column),
        }
    }

    /// The first cell of `area` that survives (the one that becomes the moved area's first).
    fn first_kept(&self, area: Area) -> Option<Cell> {
        let (a, b) = self.along(area);
        let n = (a..=b).find(|n| !self.lines.deleted(*n))?;
        Some(match self.lines.axis {
            Line::Row => Cell { row: n, ..area.first },
            Line::Column => Cell {
                column: n,
                ..area.first
            },
        })
    }

    /// A space-separated list of ranges moved; `None` when every range is gone.
    pub fn sqref(&self, text: &str) -> Option<String> {
        self.ranges(text, false)
    }

    /// A rule's ranges moved, each ending on the line before inserted lines grown over them
    /// (inserted lines take the rules of the line before: measured).
    pub fn rule_sqref(&self, text: &str) -> Option<String> {
        self.ranges(text, true)
    }

    fn ranges(&self, text: &str, rule: bool) -> Option<String> {
        if self.lines.moved.is_some() {
            return self.moved_ranges(text);
        }
        let kept: Vec<String> = text
            .split_whitespace()
            .filter_map(|r| Area::parse_lenient(r).ok())
            .filter_map(|a| {
                let grown = rule && self.lines.insert && self.along(a).1 + 1 == self.lines.first();
                let mut moved = self.area(a)?;
                if grown {
                    let limit = self.lines.axis.limit();
                    match self.lines.axis {
                        Line::Row => moved.last.row = (moved.last.row + self.lines.count()).min(limit),
                        Line::Column => moved.last.column = (moved.last.column + self.lines.count()).min(limit),
                    }
                }
                Some(moved)
            })
            .filter_map(|a| a.reference().ok())
            .collect();
        (!kept.is_empty()).then(|| kept.join(" "))
    }

    /// A move's ranges: each area's cells where the move puts them (split where the move
    /// parts its lines), pieces that meet along the axis joined again (measured: Excel's
    /// `B2:D4` with row 2 moved before 6 is `B2:D3 B5:D5`; with rows 3:4 before 2, `B2:D4`).
    fn moved_ranges(&self, text: &str) -> Option<String> {
        let mut pieces: Vec<Area> = text
            .split_whitespace()
            .filter_map(|r| Area::parse_lenient(r).ok())
            .flat_map(|a| self.pieces(a))
            .collect();
        let key = |a: &Area| match self.lines.axis {
            Line::Row => (a.first.column, a.last.column, a.first.row),
            Line::Column => (a.first.row, a.last.row, a.first.column),
        };
        pieces.sort_by_key(key);
        let mut joined: Vec<Area> = Vec::new();
        for piece in pieces {
            if let Some(last) = joined.last_mut() {
                let (c, d, _) = key(last);
                let (e, f, start) = key(&piece);
                if (c, d) == (e, f) && self.along(*last).1 + 1 == start {
                    last.last = piece.last;
                    continue;
                }
            }
            joined.push(piece);
        }
        joined.sort_by_key(|a| (a.first.row, a.first.column));
        let kept: Vec<String> = joined.iter().filter_map(|a| a.reference().ok()).collect();
        (!kept.is_empty()).then(|| kept.join(" "))
    }

    /// An area's cells where a move puts them: one area for each run of its lines that
    /// stays together (the move's permutation is straight between its block's ends and its
    /// destination).
    fn pieces(&self, area: Area) -> Vec<Area> {
        let (a, b) = self.along(area);
        match self.lines.parts(a, b) {
            Some(parts) => parts.into_iter().map(|(x, y)| self.with_along(area, x, y)).collect(),
            None => self.area(area).into_iter().collect(),
        }
    }

    fn with_along(&self, area: Area, a: u32, b: u32) -> Area {
        match self.lines.axis {
            Line::Row => Area {
                first: Cell { row: a, ..area.first },
                last: Cell { row: b, ..area.last },
            },
            Line::Column => Area {
                first: Cell {
                    column: a,
                    ..area.first
                },
                last: Cell { column: b, ..area.last },
            },
        }
    }

    /// For a move: the cell, as numbered before it, that becomes the first of `sqref`'s
    /// moved ranges.
    fn moved_first(&self, sqref: &str) -> Option<Cell> {
        let new = self.moved_ranges(sqref)?;
        let first = Area::parse_lenient(new.split_whitespace().next()?).ok()?.first;
        Some(match self.lines.axis {
            Line::Row => Cell {
                row: self.lines.origin(first.row),
                ..first
            },
            Line::Column => Cell {
                column: self.lines.origin(first.column),
                ..first
            },
        })
    }

    /// A rule's formula, relative to the first cell of `sqref`, as the formula of the cell
    /// that becomes the moved range's first; counted in `tally`.
    pub fn rule(&self, text: &str, sqref: &str, tally: &mut Tally) -> String {
        let first = sqref.split_whitespace().find_map(|r| Area::parse_lenient(r).ok());
        let moved = first
            .and_then(|area| {
                let to = if self.lines.moved.is_some() {
                    self.moved_first(sqref)?
                } else {
                    self.first_kept(area)?
                };
                Some((area.first, to))
            })
            .and_then(|(from, to)| {
                shift(
                    text,
                    i64::from(to.row) - i64::from(from.row),
                    i64::from(to.column) - i64::from(from.column),
                )
                .ok()
            })
            .unwrap_or_else(|| text.to_owned());
        let place = format!("{}{}", self.prefix, sqref.split_whitespace().next().unwrap_or("?"));
        tally.formula(self.refs, &moved, true, &place).unwrap_or(moved)
    }
}

/// A shared formula group: its master's cell and text, and whether it stays shared.
struct Group {
    master: Cell,
    text: String,
    keep: bool,
}

/// The rewritten `sheetData`.
pub(super) fn sheet_data(data: &Element, ctx: &Ctx<'_>, tally: &mut Tally) -> Element {
    let groups = groups(data, ctx);
    let mut rows: Vec<Node> = Vec::with_capacity(data.children().len());
    let insert_at = ctx.lines.insert.then(|| ctx.lines.first());
    let mut before: Option<Arc<Element>> = None;
    let mut inserted = false;
    let mut last_row = 0;
    for node in data.children().iter() {
        let Some(row) = node.as_element().filter(|e| is(e, "row")) else {
            rows.push(node.clone());
            continue;
        };
        let r = row
            .attribute(None, "r")
            .and_then(|r| r.parse().ok())
            .unwrap_or(last_row + 1);
        last_row = r;
        if let (Some(at), Line::Row) = (insert_at, ctx.lines.axis) {
            if !inserted && r >= at {
                inserted = true;
                rows.extend(new_rows(before.as_deref(), at, ctx));
            }
        }
        if let Some(new) = self::row(row, r, ctx, &groups, tally) {
            rows.push(Node::Element(Arc::new(new)));
        }
        if r < insert_at.unwrap_or(0) {
            before = (r + 1 == insert_at.unwrap_or(0)).then(|| Arc::clone(row));
        }
    }
    if let (Some(at), Line::Row, false) = (insert_at, ctx.lines.axis, inserted) {
        rows.extend(new_rows(before.as_deref(), at, ctx));
    }
    if ctx.lines.moved.is_some() && ctx.lines.axis == Line::Row {
        in_order(&mut rows, |row| row.attribute(None, "r").and_then(|r| r.parse().ok()));
    }
    Element::new(
        Arc::clone(data.name()),
        data.namespaces().to_vec(),
        data.attributes().to_vec(),
        rows,
    )
}

/// The rows inserted before row `at`, each with the format of the row above (`above`):
/// its height and style, and each of its styled cells' style (not hiding).
fn new_rows(above: Option<&Element>, at: u32, ctx: &Ctx<'_>) -> Vec<Node> {
    let Some(above) = above else { return Vec::new() };
    let keep = ["s", "customFormat", "ht", "customHeight", "spans", "x14ac:dyDescent"];
    let styled: Vec<(u32, String)> = above
        .child_elements()
        .filter(|c| is(c, "c"))
        .filter_map(|c| {
            let s = c.attribute(None, "s").filter(|s| *s != "0")?;
            let cell = Cell::parse(c.attribute(None, "r")?).ok()?;
            Some((cell.column, s.to_owned()))
        })
        .collect();
    let row_styled = above.attribute(None, "s").is_some() || above.attribute(None, "ht").is_some();
    if styled.is_empty() && !row_styled {
        return Vec::new();
    }
    (at..at + ctx.lines.count())
        .map(|r| {
            let mut row = Owned::like(above.name(), "row").with_attr("r", &r.to_string());
            for attribute in above.attributes() {
                let name = attribute.name.local();
                let full = match attribute.name.prefix() {
                    Some(p) => format!("{p}:{name}"),
                    None => name.to_owned(),
                };
                if keep.contains(&full.as_str()) {
                    row.set_attr(&full, &attribute.value);
                }
            }
            for (column, s) in &styled {
                let reference = super::a1(Cell {
                    row: r,
                    column: *column,
                });
                row.push(
                    Owned::like(above.name(), "c")
                        .with_attr("r", &reference)
                        .with_attr("s", s),
                );
            }
            Node::Element(Arc::new(row.close()))
        })
        .collect()
}

/// One row rewritten; `None` when it is deleted.
fn row(
    row: &Arc<Element>,
    r: u32,
    ctx: &Ctx<'_>,
    groups: &BTreeMap<String, Group>,
    tally: &mut Tally,
) -> Option<Element> {
    let new_r = match ctx.lines.axis {
        Line::Row => ctx.lines.line(r)?,
        Line::Column => r,
    };
    let mut owned = Owned::open(row);
    if new_r != r {
        owned.set_attr("r", &new_r.to_string());
    }
    let cells = owned.places("c");
    let mut removed = Vec::new();
    let mut left_style: Option<(u32, String)> = None;
    for place in cells.iter().copied() {
        let Some(element) = owned.read(place) else { continue };
        let Some(at) = element.attribute(None, "r").and_then(|a| Cell::parse(a).ok()) else {
            continue;
        };
        if ctx.lines.axis == Line::Column && ctx.lines.insert && at.column + 1 == ctx.lines.first() {
            left_style = element
                .attribute(None, "s")
                .filter(|s| *s != "0")
                .map(|s| (at.column, s.to_owned()));
        }
        let Some(to) = ctx.cell(at) else {
            removed.push(place);
            continue;
        };
        let formula = element.child_elements().find(|e| is(e, "f")).cloned();
        if to == at && formula.is_none() {
            continue;
        }
        let Some(cell) = owned.at(place) else { continue };
        if to != at {
            cell.set_attr("r", &super::a1(to));
        }
        if let Some(f) = formula {
            self::formula(cell, &f, at, to, ctx, groups, tally);
        }
    }
    for place in removed.into_iter().rev() {
        owned.remove(place);
    }
    if let (Some((column, s)), Line::Column) = (left_style, ctx.lines.axis) {
        let at = owned
            .elements()
            .into_iter()
            .filter(|(_, n)| n == "c")
            .find(|(p, _)| {
                owned
                    .read(*p)
                    .and_then(|c| Cell::parse(c.attribute(None, "r")?).ok())
                    .is_some_and(|c| c.column > column)
            })
            .map_or(owned.len(), |(p, _)| p);
        for (i, n) in (column + 1..column + 1 + ctx.lines.count()).enumerate() {
            let reference = super::a1(Cell { row: new_r, column: n });
            owned.insert(
                at + i,
                Owned::like(row.name(), "c")
                    .with_attr("r", &reference)
                    .with_attr("s", &s),
            );
        }
    }
    if ctx.lines.axis == Line::Column && owned.attr("spans").is_some() {
        spans(&mut owned);
    }
    let row = owned.close();
    if ctx.lines.moved.is_some() && ctx.lines.axis == Line::Column {
        return Some(cells_in_order(&row));
    }
    Some(row)
}

/// A row's cells put back in column order after a move of columns.
fn cells_in_order(row: &Element) -> Element {
    let mut cells = row.children().to_vec();
    in_order(&mut cells, |c| {
        is(c, "c")
            .then(|| Cell::parse(c.attribute(None, "r")?).ok().map(|c| c.column))
            .flatten()
    });
    Element::new(
        Arc::clone(row.name()),
        row.namespaces().to_vec(),
        row.attributes().to_vec(),
        cells,
    )
}

/// `nodes`' elements put in order by `key` where a move left them out of it (the other
/// nodes kept in their places, an element without a key kept after the keyed one before it).
fn in_order(nodes: &mut [Node], key: impl Fn(&Element) -> Option<u32>) {
    let mut last = 0;
    let mut keyed: Vec<(u32, Node)> = nodes
        .iter()
        .filter_map(|n| n.as_element().map(|e| (e, n)))
        .map(|(e, n)| {
            last = key(e).unwrap_or(last);
            (last, n.clone())
        })
        .collect();
    keyed.sort_by_key(|(k, _)| *k);
    let mut sorted = keyed.into_iter().map(|(_, n)| n);
    for slot in nodes.iter_mut().filter(|n| n.as_element().is_some()) {
        if let Some(node) = sorted.next() {
            *slot = node;
        }
    }
}

/// A row's `spans` brought to its cells' columns (taken out when it has none).
fn spans(row: &mut Owned) {
    let columns: Vec<u32> = row
        .places("c")
        .into_iter()
        .filter_map(|p| row.read(p))
        .filter_map(|c| Cell::parse(c.attribute(None, "r")?).ok())
        .map(|c| c.column)
        .collect();
    match (columns.iter().min(), columns.iter().max()) {
        (Some(a), Some(b)) => row.set_attr("spans", &format!("{a}:{b}")),
        _ => row.remove_attr("spans"),
    }
}

/// A cell's formula rewritten (the cell moved from `at` to `to`).
fn formula(
    cell: &mut Owned,
    f: &Element,
    at: Cell,
    to: Cell,
    ctx: &Ctx<'_>,
    groups: &BTreeMap<String, Group>,
    tally: &mut Tally,
) {
    let Some(place) = cell.place("f") else { return };
    let Some(owned) = cell.at(place) else { return };
    let text = owned.text();
    let address = format!("{}{}", ctx.prefix, super::a1(to));
    let kind = f.attribute(None, "t").unwrap_or("normal");
    if kind == "shared" {
        let si = f.attribute(None, "si").unwrap_or_default();
        let Some(group) = groups.get(si) else { return };
        if group.keep {
            if group.master == at {
                if let Some(new) = tally.formula(ctx.refs, &text, true, &address) {
                    owned.set_text(&new);
                }
                if let Some(area) = f.attribute(None, "ref").and_then(|r| Area::parse_lenient(r).ok()) {
                    if let Some(moved) = ctx.area(area).and_then(|a| a.reference().ok()) {
                        owned.set_attr("ref", &moved);
                    }
                }
            }
            return;
        }
        let own = member(group, at).unwrap_or(text);
        let new = tally.formula(ctx.refs, &own, true, &address).unwrap_or(own);
        for name in ["t", "si", "ref"] {
            owned.remove_attr(name);
        }
        owned.set_text(&new);
        return;
    }
    if let Some(new) = tally.formula(ctx.refs, &text, true, &address) {
        owned.set_text(&new);
    }
    if kind == "array" {
        if let Some(area) = f.attribute(None, "ref").and_then(|r| Area::parse_lenient(r).ok()) {
            if let Some(moved) = ctx.area(area).and_then(|a| a.reference().ok()) {
                owned.set_attr("ref", &moved);
            }
        }
    }
}

/// A shared group's member's own text at `at`.
fn member(group: &Group, at: Cell) -> Option<String> {
    shift(
        &group.text,
        i64::from(at.row) - i64::from(group.master.row),
        i64::from(at.column) - i64::from(group.master.column),
    )
    .ok()
}

/// The sheet's shared formula groups, by `si`, each decided: kept shared where its master
/// stays and every member's rewritten text is the rewritten master's, moved.
fn groups(data: &Element, ctx: &Ctx<'_>) -> BTreeMap<String, Group> {
    let mut masters: BTreeMap<String, Group> = BTreeMap::new();
    let mut members: BTreeMap<String, Vec<Cell>> = BTreeMap::new();
    for row in data.child_elements().filter(|e| is(e, "row")) {
        for c in row.child_elements().filter(|e| is(e, "c")) {
            let Some(f) = c.child_elements().find(|e| is(e, "f")) else {
                continue;
            };
            if f.attribute(None, "t") != Some("shared") {
                continue;
            }
            let (Some(si), Some(at)) = (
                f.attribute(None, "si"),
                c.attribute(None, "r").and_then(|r| Cell::parse(r).ok()),
            ) else {
                continue;
            };
            if f.attribute(None, "ref").is_some() {
                masters.insert(
                    si.to_owned(),
                    Group {
                        master: at,
                        text: crate::items::leading_text(f).unwrap_or_default(),
                        keep: true,
                    },
                );
            } else {
                members.entry(si.to_owned()).or_default().push(at);
            }
        }
    }
    let quiet = |text: &str| {
        ctx.refs
            .formula(text, true)
            .ok()
            .map(|r| r.map_or_else(|| text.to_owned(), |r| r.text))
    };
    for (si, group) in &mut masters {
        // measured (move_rows_3_4_before_2): a group the move parts is shared no longer
        let along = |c: Cell| match ctx.lines.axis {
            Line::Row => c.row,
            Line::Column => c.column,
        };
        let carried = |c: Cell| ctx.lines.carried(along(c), along(c));
        let parted = ctx.lines.moved.is_some()
            && members
                .get(si)
                .into_iter()
                .flatten()
                .any(|&at| carried(at) != carried(group.master));
        if parted {
            group.keep = false;
            continue;
        }
        let Some(master_to) = ctx.cell(group.master) else {
            group.keep = false;
            continue;
        };
        let master_new = quiet(&group.text);
        group.keep = members.get(si).into_iter().flatten().all(|&at| {
            let Some(to) = ctx.cell(at) else { return true };
            let own = member(group, at).and_then(|t| quiet(&t));
            let moved = master_new.as_deref().and_then(|m| {
                shift(
                    m,
                    i64::from(to.row) - i64::from(master_to.row),
                    i64::from(to.column) - i64::from(master_to.column),
                )
                .ok()
            });
            own.is_some() && own == moved && !own.as_deref().is_some_and(reads_ref)
        }) && !master_new.as_deref().is_some_and(reads_ref);
    }
    masters
}

/// `cols` rewritten: each run of columns moved, grown or shrunk; inserted columns take the
/// width and style of the column to their left. `None` when no column is left.
pub(super) fn cols(cols: &Element, lines: &Lines) -> Option<Element> {
    let mut runs: Vec<(u32, u32, Arc<Element>)> = Vec::new();
    for col in cols.child_elements().filter(|e| is(e, "col")) {
        let (Some(min), Some(max)) = (
            col.attribute(None, "min").and_then(|v| v.parse::<u32>().ok()),
            col.attribute(None, "max").and_then(|v| v.parse::<u32>().ok()),
        ) else {
            continue;
        };
        if let Some(parts) = lines.parts(min, max) {
            runs.extend(parts.into_iter().map(|(a, b)| (a, b, Arc::clone(col))));
            continue;
        }
        let left = lines.insert && (min..=max).contains(&(lines.first().saturating_sub(1)));
        let Some((a, b)) = lines.span(min, max) else { continue };
        let b = if left && max + 1 == lines.first() {
            b + lines.count()
        } else {
            b
        };
        runs.push((a, b.min(Line::Column.limit()), Arc::clone(col)));
    }
    if runs.is_empty() {
        return None;
    }
    runs.sort_by_key(|r| r.0);
    let children: Vec<Node> = runs
        .into_iter()
        .map(|(a, b, col)| {
            let mut owned = Owned::open(&col);
            owned.set_attr("min", &a.to_string());
            owned.set_attr("max", &b.to_string());
            Node::Element(Arc::new(owned.close()))
        })
        .collect();
    Some(Element::new(
        Arc::clone(cols.name()),
        cols.namespaces().to_vec(),
        cols.attributes().to_vec(),
        children,
    ))
}

/// The worksheet's other children that hold places, rewritten in `root`: merged areas,
/// conditional formats, data validations, hyperlinks, the autofilter, the dimension, panes
/// and selections, page breaks and the `x14` rules.
pub(super) fn places(root: &mut Owned, ctx: &Ctx<'_>, tally: &mut Tally) {
    for (place, name) in root.elements().into_iter().rev() {
        let Some(child) = root.at(place) else { continue };
        let gone = match name.as_str() {
            "dimension" => {
                if let Some(moved) = child.attr("ref").and_then(|r| moved_area(r, ctx)) {
                    child.set_attr("ref", &moved);
                }
                false
            }
            "mergeCells" => list(child, "mergeCell", "ref", "merges", ctx, tally, |_, _, _, _| {}),
            "hyperlinks" => list(child, "hyperlink", "ref", "hyperlinks", ctx, tally, |_, _, _, _| {}),
            "dataValidations" => list(child, "dataValidation", "sqref", "validations", ctx, tally, rules),
            "conditionalFormatting" => {
                let sqref = child.attr("sqref").unwrap_or_default().to_owned();
                match ctx.rule_sqref(&sqref) {
                    Some(new) => {
                        rules(child, &sqref, ctx, tally);
                        child.set_attr("sqref", &new);
                        false
                    }
                    None => {
                        tally.removed("conditional_formats");
                        true
                    }
                }
            }
            // measured: a filter whose header row is deleted goes (with its _FilterDatabase
            // name: mod.rs); one whose first column is, shrinks
            "autoFilter" => match child.attr("ref").and_then(|r| filter_area(r, ctx)) {
                Some(moved) => {
                    filter_columns(child, ctx);
                    child.set_attr("ref", &moved);
                    false
                }
                None => {
                    tally.removed("autofilter");
                    true
                }
            },
            "sheetViews" => {
                // a move's insert grows a frozen pane as an insert does (measured:
                // plan_move_column_C_before_A); its delete leaves views be
                match ctx.lines.steps() {
                    Some((insert, _)) => views(
                        child,
                        &Ctx {
                            lines: &insert,
                            refs: ctx.refs,
                            prefix: ctx.prefix.clone(),
                        },
                    ),
                    None => views(child, ctx),
                }
                false
            }
            "rowBreaks" | "colBreaks" => {
                breaks(child, ctx, name == "rowBreaks");
                false
            }
            "extLst" => {
                extensions(child, ctx, tally);
                false
            }
            _ => false,
        };
        if gone {
            root.remove(place);
        }
    }
}

/// An autofilter's area moved; `None` when its header row is deleted.
fn filter_area(text: &str, ctx: &Ctx<'_>) -> Option<String> {
    let area = Area::parse_lenient(text).ok()?;
    if ctx.lines.axis == Line::Row && ctx.lines.deleted(area.first.row) {
        return None;
    }
    ctx.area(area)?.reference().ok()
}

fn moved_area(text: &str, ctx: &Ctx<'_>) -> Option<String> {
    ctx.area(Area::parse_lenient(text).ok()?)?.reference().ok()
}

/// A list's items, each placed by `attr`, moved; those left with no cell (and merges left
/// one cell) taken out and counted as `kind`. Whether the list is left empty.
fn list(
    holder: &mut Owned,
    item: &str,
    attr: &str,
    kind: &'static str,
    ctx: &Ctx<'_>,
    tally: &mut Tally,
    each: fn(&mut Owned, &str, &Ctx<'_>, &mut Tally),
) -> bool {
    for place in holder.places(item).into_iter().rev() {
        let Some(child) = holder.at(place) else { continue };
        let old = child.attr(attr).unwrap_or_default().to_owned();
        let new = if kind == "validations" {
            ctx.rule_sqref(&old)
        } else {
            ctx.sqref(&old)
        }
        .filter(|n| kind != "merges" || Area::parse_lenient(n).is_ok_and(|a| a.first != a.last));
        match new {
            Some(new) => {
                each(child, &old, ctx, tally);
                child.set_attr(attr, &new);
            }
            None => {
                holder.remove(place);
                tally.removed(kind);
            }
        }
    }
    let left = holder.places(item).len();
    if holder.attr("count").is_some() {
        holder.set_attr("count", &left.to_string());
    }
    left == 0
}

/// A rule's formulas (`formula`, `formula1`, `formula2`) rewritten for the range `sqref`.
fn rules(rule: &mut Owned, sqref: &str, ctx: &Ctx<'_>, tally: &mut Tally) {
    for (place, name) in rule.elements() {
        let Some(child) = rule.at(place) else { continue };
        match name.as_str() {
            "formula" | "formula1" | "formula2" => {
                let text = child.text();
                let new = ctx.rule(&text, sqref, tally);
                if new != text {
                    child.set_text(&new);
                }
            }
            "cfRule" => rules(child, sqref, ctx, tally),
            _ => {}
        }
    }
}

/// An autofilter's `filterColumn colId`s (relative to its first column) kept on their
/// columns; a deleted column's filter taken out.
fn filter_columns(filter: &mut Owned, ctx: &Ctx<'_>) {
    if ctx.lines.axis != Line::Column {
        return;
    }
    let Some(area) = filter.attr("ref").and_then(|r| Area::parse_lenient(r).ok()) else {
        return;
    };
    let Some(new_first) = ctx.area(area).map(|a| a.first.column) else {
        return;
    };
    for place in filter.places("filterColumn").into_iter().rev() {
        let Some(column) = filter.at(place) else { continue };
        let Some(id) = column.attr("colId").and_then(|v| v.parse::<u32>().ok()) else {
            continue;
        };
        match ctx.lines.line(area.first.column + id) {
            Some(n) => column.set_attr("colId", &(n - new_first).to_string()),
            None => {
                filter.remove(place);
            }
        }
    }
}

/// A frozen pane grown by the lines inserted inside its frozen lines, its top left cell (its
/// first scrolled cell) moved on by as many; nothing else in a view moves. Measured
/// (excel/observations/structure-excel.json): over every insert and delete of rows and
/// columns of Grid, frozen at B2, Excel kept the pane (one row, one column, B2) and the
/// selection C3, except an insert at row 1 (two rows frozen, B3) or column A (two columns,
/// C2). A top left cell moved as a reference lands in the frozen lines when row 1 or column
/// A is deleted (B1, A2), and Excel asks to repair such a sheet
/// (structure-roundtrip-excel.json: delete_row_1, delete_rows_1_5, delete_column_A,
/// delete_columns_A_E).
fn views(views: &mut Owned, ctx: &Ctx<'_>) {
    if !ctx.lines.insert {
        return;
    }
    for (place, _) in views.elements() {
        let Some(view) = views.at(place) else { continue };
        let origin = view
            .attr("topLeftCell")
            .and_then(|c| Cell::parse(c).ok())
            .unwrap_or(Cell { row: 1, column: 1 });
        for (at, name) in view.elements() {
            if name != "pane" {
                continue;
            }
            let Some(pane) = view.at(at) else { continue };
            if !matches!(pane.attr("state"), Some("frozen" | "frozenSplit")) {
                continue;
            }
            let (key, start) = match ctx.lines.axis {
                Line::Row => ("ySplit", origin.row),
                Line::Column => ("xSplit", origin.column),
            };
            // a frozen split counts whole lines
            let Some(split) = pane.attr(key).and_then(|v| v.parse::<u32>().ok()) else {
                continue;
            };
            let unfrozen = start.saturating_add(split);
            if ctx.lines.first() >= unfrozen {
                continue;
            }
            let Some(cell) = pane.attr("topLeftCell").and_then(|c| Cell::parse(c).ok()) else {
                continue;
            };
            let limit = ctx.lines.axis.limit();
            let on = |n: u32| n.saturating_add(ctx.lines.count()).min(limit);
            pane.set_attr(key, &on(split).to_string());
            let moved = match ctx.lines.axis {
                Line::Row => Cell {
                    row: on(cell.row),
                    ..cell
                },
                Line::Column => Cell {
                    column: on(cell.column),
                    ..cell
                },
            };
            pane.set_attr("topLeftCell", &super::a1(moved));
        }
    }
}

/// Page breaks (`brk id`: the line a break follows) moved; a deleted line's break gone.
fn breaks(holder: &mut Owned, ctx: &Ctx<'_>, rows: bool) {
    if rows != (ctx.lines.axis == Line::Row) {
        return;
    }
    for place in holder.places("brk").into_iter().rev() {
        let Some(brk) = holder.at(place) else { continue };
        match brk
            .attr("id")
            .and_then(|v| v.parse::<u32>().ok())
            .map(|id| ctx.lines.line(id))
        {
            Some(Some(n)) => brk.set_attr("id", &n.to_string()),
            Some(None) => {
                holder.remove(place);
            }
            None => {}
        }
    }
    let left = holder.places("brk").len().to_string();
    for attr in ["count", "manualBreakCount"] {
        if holder.attr(attr).is_some() {
            holder.set_attr(attr, &left);
        }
    }
}

/// The `x14` rules of a worksheet's extensions: each `xm:sqref` moved and the `xm:f` beside
/// it rewritten for it; a rule left with no cell taken out.
fn extensions(owned: &mut Owned, ctx: &Ctx<'_>, tally: &mut Tally) -> bool {
    let sqref = owned
        .elements()
        .into_iter()
        .find(|(_, n)| n == "sqref")
        .and_then(|(p, _)| owned.read(p))
        .map(|e| crate::items::leading_text(&e).unwrap_or_default());
    if let Some(sqref) = sqref {
        let Some(new) = ctx.rule_sqref(&sqref) else {
            tally.removed(if owned.local() == "dataValidation" {
                "validations"
            } else {
                "conditional_formats"
            });
            return true;
        };
        xm_formulas(owned, &sqref, ctx, tally);
        if let Some(place) = owned.place("sqref") {
            if let Some(child) = owned.at(place) {
                child.set_text(&new);
            }
        }
        return false;
    }
    for (place, _) in owned.elements().into_iter().rev() {
        let gone = owned.at(place).is_some_and(|child| extensions(child, ctx, tally));
        if gone {
            owned.remove(place);
        }
    }
    false
}

fn xm_formulas(owned: &mut Owned, sqref: &str, ctx: &Ctx<'_>, tally: &mut Tally) {
    for (place, name) in owned.elements() {
        let Some(child) = owned.at(place) else { continue };
        if name == "f" {
            let text = child.text();
            let new = ctx.rule(&text, sqref, tally);
            if new != text {
                child.set_text(&new);
            }
        } else if name != "sqref" {
            xm_formulas(child, sqref, ctx, tally);
        }
    }
}

/// A formula reading `#REF!` (as written).
pub(super) fn reads_ref(text: &str) -> bool {
    text.contains(REF)
}

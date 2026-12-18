//! Owns: a table frame marked against its base version ([`marked`]): its rows aligned by
//! `difflib` on their cells' texts, then its columns on the cells of the rows both have;
//! within a changed stretch the most pairs that are alike in order (half their cells the
//! same, or their texts close), the rest removed or added. Cells of both marked word by
//! word; added rows and columns marked inserted; removed ones put back struck where they
//! were ([`insert_row`], [`insert_column`], their height and width the base's, the frame
//! grown by them).
//!
//! A table with merged cells is marked cell by cell where both have the same grid; a table
//! that cannot be aligned (merged cells on another grid, rows of uneven length) is
//! [`Table::Unaligned`]: a line names it, its cells are not marked.
//!
//! Must not: lay the table out (its rows' drawn heights are the renderer's).

use crate::table::structure::{insert_column, insert_row};
use crate::touched::canonical;
use ooxml_base::difflib::{opcodes, ratio, Tag};
use ooxml_drawingml::redline::{inserted_body, marked_body, same_text, struck_body};
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, child, children, local};
use ooxml_xml::{Children, Element, Node};
use std::sync::Arc;

/// What a table frame's diff found.
#[derive(Debug)]
pub(in crate::redline) enum Table {
    /// The same text and look.
    Alike,
    /// The same text, another look or place.
    Formatted,
    /// Its text changed: the frame marked.
    Marked(Element),
    /// Its text changed in a way the cells cannot be aligned.
    Unaligned,
}

/// A row's or a column's place in the marked table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Slot {
    /// Both have it: (base, new).
    Both(usize, usize),
    /// Only the base: put back struck.
    Old(usize),
    /// Only the new version: marked inserted.
    New(usize),
}

impl Slot {
    fn base(self) -> Option<usize> {
        match self {
            Slot::Both(i, _) | Slot::Old(i) => Some(i),
            Slot::New(_) => None,
        }
    }
}

/// A table read: its grid's widths, its rows' heights and cells.
struct Grid<'a> {
    table: &'a Element,
    widths: Vec<String>,
    heights: Vec<String>,
    cells: Vec<Vec<&'a Element>>,
}

impl<'a> Grid<'a> {
    fn of(frame: &'a Element) -> Option<Grid<'a>> {
        let table = child(frame, "graphic")
            .and_then(|g| child(g, "graphicData"))
            .and_then(|d| child(d, "tbl"))?;
        let widths = child(table, "tblGrid")
            .map(|g| {
                children(g, "gridCol")
                    .map(|c| attr(c, "w").unwrap_or("0").to_owned())
                    .collect()
            })
            .unwrap_or_default();
        let rows: Vec<&Element> = children(table, "tr").collect();
        Some(Grid {
            table,
            widths,
            heights: rows.iter().map(|r| attr(r, "h").unwrap_or("0").to_owned()).collect(),
            cells: rows.iter().map(|r| children(r, "tc").collect()).collect(),
        })
    }

    fn even(&self) -> bool {
        self.cells.iter().all(|row| row.len() == self.widths.len())
    }

    fn merged(&self) -> bool {
        let spans = ["gridSpan", "rowSpan", "hMerge", "vMerge"];
        self.cells
            .iter()
            .flatten()
            .any(|c| spans.iter().any(|s| attr(c, s).is_some()))
    }

    fn cell(&self, row: usize, column: usize) -> Option<&'a Element> {
        self.cells.get(row).and_then(|r| r.get(column)).copied()
    }

    /// A cell's text, paragraph by paragraph.
    fn key(&self, row: usize, column: usize) -> String {
        let body = self.cell(row, column).and_then(|c| child(c, "txBody"));
        body.map(|b| {
            children(b, "p")
                .map(Element::text_content)
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default()
    }

    /// Each row's cells' texts, of the columns `columns` (all where `None`).
    fn rows(&self, columns: Option<&[usize]>) -> Vec<Vec<String>> {
        let all: Vec<usize> = (0..self.widths.len()).collect();
        let columns = columns.unwrap_or(&all);
        (0..self.cells.len())
            .map(|r| columns.iter().map(|&c| self.key(r, c)).collect())
            .collect()
    }

    /// Each column's cells' texts, of the rows `rows`.
    fn columns(&self, rows: &[usize]) -> Vec<Vec<String>> {
        (0..self.widths.len())
            .map(|c| rows.iter().map(|&r| self.key(r, c)).collect())
            .collect()
    }
}

/// How alike (`difflib`'s ratio on their joined texts) two rows or columns of a changed
/// stretch may be at least and still be one row (column) changed.
const ALIKE: f64 = 0.5;

/// How alike two rows (columns) of a changed stretch are, where they are one changed: the
/// share of the shorter's cells found in the other (empty cells not counted) where it is
/// half or more, or the ratio of their texts where that is [`ALIKE`] or more, the greater.
fn alike(a: &[String], b: &[String]) -> Option<f64> {
    let filled = |list: &[String]| list.iter().filter(|t| !t.is_empty()).count();
    let mut left: Vec<&String> = b.iter().filter(|t| !t.is_empty()).collect();
    let mut common = 0_usize;
    for text in a.iter().filter(|t| !t.is_empty()) {
        if let Some(at) = left.iter().position(|t| *t == text) {
            left.swap_remove(at);
            common += 1;
        }
    }
    let shorter = filled(a).min(filled(b));
    let share = if shorter > 0 {
        common as f64 / shorter as f64
    } else {
        0.0
    };
    let joined = |list: &[String]| list.join("\u{1f}").chars().collect::<Vec<char>>();
    let close = ratio(&joined(a), &joined(b));
    let score = if share >= 0.5 { share.max(close) } else { close };
    (score >= ALIKE).then_some(score)
}

/// The slots of two sequences aligned by `difflib` on their texts; within a changed stretch,
/// the pairs most [`alike`] in order (the rest removed or added where they fall).
fn slots(old: &[Vec<String>], new: &[Vec<String>]) -> Vec<Slot> {
    let key = |list: &[Vec<String>]| list.iter().map(|cells| cells.join("\u{1f}")).collect::<Vec<_>>();
    let mut out = Vec::new();
    for op in opcodes(&key(old), &key(new)) {
        if op.tag == Tag::Equal {
            out.extend((0..op.i2 - op.i1).map(|k| Slot::Both(op.i1 + k, op.j1 + k)));
            continue;
        }
        let (a, b) = (
            old.get(op.i1..op.i2).unwrap_or_default(),
            new.get(op.j1..op.j2).unwrap_or_default(),
        );
        out.extend(paired(a, b).into_iter().map(|slot| match slot {
            Slot::Both(i, j) => Slot::Both(op.i1 + i, op.j1 + j),
            Slot::Old(i) => Slot::Old(op.i1 + i),
            Slot::New(j) => Slot::New(op.j1 + j),
        }));
    }
    out
}

/// The pairs of `a` and `b` in order that are most [`alike`] together, the rest between
/// them removed then added.
fn paired(a: &[Vec<String>], b: &[Vec<String>]) -> Vec<Slot> {
    let (n, m) = (a.len(), b.len());
    let score = |i: usize, j: usize| match (a.get(i), b.get(j)) {
        (Some(x), Some(y)) => alike(x, y),
        _ => None,
    };
    // best[i][j]: the most likeness of pairs of a[i..] and b[j..]
    let mut best = vec![vec![0.0_f64; m + 1]; n + 1];
    let at = |best: &[Vec<f64>], i: usize, j: usize| best.get(i).and_then(|r| r.get(j)).copied().unwrap_or(0.0);
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            let take = score(i, j).map_or(0.0, |s| s + at(&best, i + 1, j + 1));
            let value = take.max(at(&best, i + 1, j)).max(at(&best, i, j + 1));
            if let Some(cell) = best.get_mut(i).and_then(|r| r.get_mut(j)) {
                *cell = value;
            }
        }
    }
    let (mut i, mut j, mut out) = (0, 0, Vec::new());
    let (mut olds, mut news) = (Vec::new(), Vec::new());
    while i < n || j < m {
        let here = at(&best, i, j);
        let pair = score(i, j).is_some_and(|s| (s + at(&best, i + 1, j + 1) - here).abs() < 1e-12);
        if pair {
            out.append(&mut olds);
            out.append(&mut news);
            out.push(Slot::Both(i, j));
            (i, j) = (i + 1, j + 1);
        } else if i < n && (j >= m || at(&best, i + 1, j) >= at(&best, i, j + 1)) {
            olds.push(Slot::Old(i));
            i += 1;
        } else {
            news.push(Slot::New(j));
            j += 1;
        }
    }
    out.append(&mut olds);
    out.append(&mut news);
    out
}

/// The columns and rows of two even tables aligned: the rows first, by all their cells (a
/// column added or removed leaves most of a row's cells); then the columns, by the cells of
/// the rows both have.
fn aligned(old: &Grid<'_>, new: &Grid<'_>) -> (Vec<Slot>, Vec<Slot>) {
    let rows = slots(&old.rows(None), &new.rows(None));
    let (kept_old, kept_new): (Vec<usize>, Vec<usize>) = rows
        .iter()
        .filter_map(|s| if let Slot::Both(i, j) = s { Some((*i, *j)) } else { None })
        .unzip();
    let columns = slots(&old.columns(&kept_old), &new.columns(&kept_new));
    (columns, rows)
}

/// The frame `now` (a table's `p:graphicFrame`) marked against `base`.
pub(in crate::redline) fn marked(base: &Element, now: &Element) -> Table {
    let (Some(old), Some(new)) = (Grid::of(base), Grid::of(now)) else {
        return Table::Unaligned;
    };
    let same_grid = old.widths.len() == new.widths.len() && old.cells.len() == new.cells.len();
    let (columns, rows) = if same_grid && (old.merged() || new.merged()) {
        let both = |n: usize| (0..n).map(|k| Slot::Both(k, k)).collect::<Vec<_>>();
        (both(new.widths.len()), both(new.cells.len()))
    } else if old.merged() || new.merged() || !old.even() || !new.even() {
        return if canonical(old.table) == canonical(new.table) {
            Table::Alike
        } else {
            Table::Unaligned
        };
    } else {
        aligned(&old, &new)
    };
    let changed = rows.iter().chain(&columns).any(|s| !matches!(s, Slot::Both(..)))
        || rows
            .iter()
            .any(|r| columns.iter().any(|c| cell_changed(&old, &new, *r, *c)));
    if !changed {
        let look = |frame: &Element| child(frame, "xfrm").map(canonical);
        return if canonical(old.table) == canonical(new.table) && look(base) == look(now) {
            Table::Alike
        } else {
            Table::Formatted
        };
    }
    put_back(&old, &new, &rows, &columns, now).map_or(Table::Unaligned, Table::Marked)
}

fn cell_changed(old: &Grid<'_>, new: &Grid<'_>, row: Slot, column: Slot) -> bool {
    let (Slot::Both(bi, ni), Slot::Both(bj, nj)) = (row, column) else {
        return false;
    };
    match (body_of(old, bi, bj), body_of(new, ni, nj)) {
        (Some(a), Some(b)) => !same_text(a, b),
        (a, b) => a.is_some() != b.is_some(),
    }
}

fn body_of<'a>(grid: &Grid<'a>, row: usize, column: usize) -> Option<&'a Element> {
    grid.cell(row, column).and_then(|cell| child(cell, "txBody"))
}

/// The frame `now` with the base's rows and columns put back and every cell marked.
fn put_back(old: &Grid<'_>, new: &Grid<'_>, rows: &[Slot], columns: &[Slot], now: &Element) -> Option<Element> {
    let mut table = Owned::open(new.table);
    let (mut wider, mut taller) = (0_i64, 0_i64);
    for (k, slot) in columns.iter().enumerate() {
        let Slot::Old(i) = slot else { continue };
        let (place, _) = insert_column(&mut table, "table", Some(k), None).ok()?;
        let width = old.widths.get(*i)?;
        let grid = table.child("tblGrid")?;
        let at = *grid.places("gridCol").get(place)?;
        grid.at(at)?.set_attr("w", width);
        wider += width.parse::<i64>().unwrap_or(0);
    }
    for (k, slot) in rows.iter().enumerate() {
        let Slot::Old(i) = slot else { continue };
        let place = insert_row(&mut table, "table", Some(k), None).ok()?;
        let height = old.heights.get(*i)?;
        let at = *table.places("tr").get(place)?;
        table.at(at)?.set_attr("h", height);
        taller += height.parse::<i64>().unwrap_or(0);
    }
    let table = table.close();
    let marked = with_cells(&table, |r, c, cell| {
        let (row, column) = (*rows.get(r)?, *columns.get(c)?);
        let body = child(cell, "txBody");
        let mark = match (row, column) {
            (Slot::Both(bi, _), Slot::Both(bj, _)) => {
                let was = old.cell(bi, bj).and_then(|c| child(c, "txBody"))?;
                let is = body?;
                if same_text(was, is) {
                    return None;
                }
                marked_body(was, is)
            }
            (Slot::Old(_), _) | (_, Slot::Old(_)) => {
                let was = old.cell(row.base()?, column.base()?).and_then(|c| child(c, "txBody"))?;
                struck_body(was)
            }
            _ => inserted_body(body?),
        };
        Some(with_body(cell, mark))
    });
    let frame = with_table(now, marked)?;
    Some(grown(&frame, wider, taller))
}

/// `table` with each cell `make` returns something for replaced: by its row and column.
fn with_cells(table: &Element, make: impl Fn(usize, usize, &Element) -> Option<Element>) -> Element {
    let mut r = 0;
    let rows = table.children().iter().map(|node| {
        let Some(row) = node.as_element().filter(|e| local(e) == "tr") else {
            return node.clone();
        };
        let mut c = 0;
        let cells = row.children().iter().map(|node| {
            let Some(cell) = node.as_element().filter(|e| local(e) == "tc") else {
                return node.clone();
            };
            let out = make(r, c, cell).map_or_else(|| node.clone(), |e| Node::Element(Arc::new(e)));
            c += 1;
            out
        });
        let out = Node::Element(Arc::new(row.with_children(Children::from_vec(cells.collect()))));
        r += 1;
        out
    });
    table.with_children(Children::from_vec(rows.collect()))
}

/// `cell` with `body` for its text body (first where it has none).
fn with_body(cell: &Element, body: Element) -> Element {
    let mut nodes: Vec<Node> = cell.children().iter().cloned().collect();
    let body = Node::Element(Arc::new(body));
    match nodes
        .iter()
        .position(|n| n.as_element().is_some_and(|e| local(e) == "txBody"))
    {
        Some(at) => {
            if let Some(slot) = nodes.get_mut(at) {
                *slot = body;
            }
        }
        None => nodes.insert(0, body),
    }
    cell.with_children(Children::from_vec(nodes))
}

/// The frame with its `a:tbl` replaced by `table`.
fn with_table(frame: &Element, table: Element) -> Option<Element> {
    let nodes = crate::reshape::child_path(frame, &["graphic", "graphicData", "tbl"])?;
    crate::reshape::replaced_at(frame, &nodes, table)
}

/// The frame with its extent grown by `wider` and `taller`, EMU.
fn grown(frame: &Element, wider: i64, taller: i64) -> Element {
    if wider == 0 && taller == 0 {
        return frame.clone();
    }
    let Some(nodes) = crate::reshape::child_path(frame, &["xfrm", "ext"]) else {
        return frame.clone();
    };
    let Some(ext) = crate::reshape::element_at(frame, &nodes) else {
        return frame.clone();
    };
    let size = |name: &str, by: i64| {
        attr(ext, name)
            .and_then(|v| v.parse::<i64>().ok())
            .map(|v| (v + by).to_string())
    };
    let mut grown = Owned::open(ext);
    if let Some(cx) = size("cx", wider) {
        grown.set_attr("cx", &cx);
    }
    if let Some(cy) = size("cy", taller) {
        grown.set_attr("cy", &cy);
    }
    crate::reshape::replaced_at(frame, &nodes, grown.close()).unwrap_or_else(|| frame.clone())
}

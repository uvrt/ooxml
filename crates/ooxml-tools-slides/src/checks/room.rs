//! Owns: how a reply says how much text fits a place ([`room_into`]: `room` and `cut`, or
//! `no_room` and why), and the rows of a table an edit's text made taller or shorter
//! ([`row_changes`]).
//!
//! Must not: count characters or decide a row's height (`ooxml_slides_layout::room` and
//! `ooxml_drawingml::layout::table`).

use super::{measured_table, pt, Measuring};
use ooxml_base::pyfmt::fixed6_trimmed;
use ooxml_drawingml::layout::table::{RowHeight, TableNeeds};
use ooxml_drawingml::read::tree::table_rows;
use ooxml_drawingml::tree::{Table, TableCell};
use ooxml_slides::Deck;
use ooxml_slides_layout::fit::OneTable;
use ooxml_slides_layout::room::{NoRoom, Room};
use ooxml_slides_layout::OnlyCells;
use serde_json::{json, Map, Value};
use std::collections::HashSet;

/// At most this many rows listed for a table; a last entry's `more` counts the rest.
const ROWS_LISTED: usize = 40;

/// What a place holds as `out` says it: `room` and, where its own text is past it, `cut`; or
/// `no_room`, why no number is told.
pub(crate) fn room_into(room: &Result<Room, NoRoom>, cut: bool, out: &mut Map<String, Value>) {
    let points = |emu: i64| fixed6_trimmed(pt(emu as f64).as_f64().unwrap_or_default());
    let why = match room {
        Ok(room) => {
            out.insert("room".into(), room_json(room));
            if cut {
                out.insert("cut".into(), Value::from(room.cut));
            }
            return;
        }
        Err(NoRoom::Grows(None)) => "the shape grows with its text".to_owned(),
        Err(NoRoom::Grows(Some(height))) => format!("the shape grows with its text, to {} pt", points(*height)),
        Err(NoRoom::Stacked) => "its letters are stacked".to_owned(),
        Err(NoRoom::Turned) => "its text is turned".to_owned(),
        Err(NoRoom::NotOneLine(height)) => format!("not one line fits: that takes {} pt", points(*height)),
    };
    out.insert("no_room".into(), Value::from(why));
}

/// How much fits: the characters, on how many lines, at what size (points).
pub(crate) fn room_json(room: &Room) -> Value {
    let at = (room.at * 100.0).round_ties_even() / 100.0;
    json!({"characters": room.characters, "lines": room.lines, "at": at})
}

/// The rows of the table `address` of `deck` whose height, as PowerPoint draws them, an edit that
/// wrote the text of `cells` changed, `table` (`a:tbl`) as the edit left it: each with its
/// `height` and what it `was` (points), the cell whose text sets it (`set_by`; none where the row
/// is as tall as stored) and what it would be without that cell (`next`), and where it grew how
/// many characters that cell must lose for the old height (`cut`). `fitted`: the edit also stored
/// the height of the rows it wrote as their text's, so that their text still sets it. `None`
/// where none differs, or it is no table on a slide.
///
/// Only for an edit that writes the text of cells there are (their text, its formatting, their
/// margins) and the rows' heights: the table's grid, spans, style and frame are read from `deck`,
/// the deck just before the edit. An edit of those needs both decks measured whole.
pub(crate) fn row_changes(
    (deck, table): (&Deck, &ooxml_xml::Element),
    address: &str,
    cells: &[(usize, usize)],
    fitted: bool,
    measuring: Measuring<'_>,
) -> Option<Value> {
    let written: HashSet<(usize, usize)> = cells.iter().copied().collect();
    let rows_written: HashSet<usize> = written.iter().map(|at| at.0).collect();
    let before = |_: &Table| OnlyCells {
        cells: written.clone(),
        rows: Vec::new(),
    };
    let after = |old: &Table| OnlyCells {
        cells: reached(old, &written),
        rows: table_rows(table, |row| rows_written.contains(&row)),
    };
    let (stated, old) = measured_table(deck, address, before, measuring, |table| {
        Some((table.stated(), table.fit.needs.cells.clone()))
    })?;
    measured_table(deck, address, after, measuring, |table| {
        let kept = table.fit.needs.cells.iter();
        let kept = kept.filter(|c| !written.contains(&(c.row, c.column)));
        let was = TableNeeds {
            cells: kept.chain(&old).cloned().collect(),
        };
        let mut least = table.stated();
        for cell in table.fit.needs.cells.iter().filter(|_| fitted) {
            if written.contains(&(cell.row, cell.column)) {
                let rows = least.iter_mut().skip(cell.row).take(cell.rows);
                rows.for_each(|height| *height = 0.0);
            }
        }
        changed(table, &was.heights(&stated), &least)
    })
}

/// The cells of `table` whose text can decide the height of a row that the text of the cells
/// `written` can change: those that end in such a row. A cell over several rows that stands in one
/// joins them all, for it leaves its last row what the ones above lack. The other rows stay as
/// they are, whatever they measure.
fn reached(table: &Table, written: &HashSet<(usize, usize)>) -> HashSet<(usize, usize)> {
    let count = table.rows.len();
    let cells = || {
        let rows = table.rows.iter().enumerate();
        rows.flat_map(|(r, row)| row.cells.iter().enumerate().map(move |(c, cell)| ((r, c), cell)))
    };
    let last = |(row, _): (usize, usize), cell: &TableCell| {
        let rows = usize::try_from(cell.row_span).unwrap_or(1).max(1);
        (row + rows).min(count).saturating_sub(1)
    };
    let spans: Vec<(usize, usize)> = (cells().filter(|(_, cell)| cell.row_span > 1))
        .map(|(at, cell)| (at.0, last(at, cell)))
        .collect();
    let mut rows = vec![false; count];
    for (at, cell) in cells().filter(|(at, _)| written.contains(at)) {
        if let Some(row) = rows.get_mut(last(at, cell)) {
            *row = true;
        }
    }
    let mut joined = true;
    while joined {
        joined = false;
        for &(first, last) in &spans {
            let span = rows.get_mut(first..=last).unwrap_or_default();
            if span.contains(&true) && span.contains(&false) {
                span.fill(true);
                joined = true;
            }
        }
    }
    let ends = |&(at, cell): &((usize, usize), &TableCell)| rows.get(last(at, cell)) == Some(&true);
    cells().filter(ends).map(|(at, _)| at).collect()
}

/// The rows of `table` not as tall as they `was`: the first [`ROWS_LISTED`], the rest counted;
/// `None` where there is none. `least`: the stored heights, 0 where one is only the text's.
fn changed(table: &OneTable<'_>, was: &[RowHeight], least: &[f64]) -> Option<Value> {
    let mut now = table.fit.needs.heights(&table.stated());
    for (row, by_text) in now.iter_mut().zip(table.fit.needs.heights(least)) {
        if row.set_by.is_none() && pt(row.height) == pt(by_text.height) {
            row.set_by = by_text.set_by;
        }
    }
    let differs = |row: &usize| match (now.get(*row), was.get(*row)) {
        (Some(now), Some(was)) => pt(now.height) != pt(was.height),
        _ => false,
    };
    let rows: Vec<usize> = (0..now.len()).filter(differs).collect();
    let listed = rows.iter().take(ROWS_LISTED);
    let mut out: Vec<Value> = listed
        .filter_map(|&row| Some(row_json(table, row, (&now, was.get(row)?.height), least)))
        .collect();
    if rows.len() > ROWS_LISTED {
        out.push(json!({"more": rows.len() - ROWS_LISTED}));
    }
    (!out.is_empty()).then_some(Value::Array(out))
}

/// Row `row` of `table`, its rows `now` so tall and at `least` so tall, and what it `was`.
fn row_json(table: &OneTable<'_>, row: usize, (now, was): (&[RowHeight], f64), least: &[f64]) -> Value {
    let mut entry = Map::new();
    entry.insert("row".into(), Value::from(row));
    let Some(RowHeight { height, set_by }) = now.get(row).copied() else {
        return Value::Object(entry);
    };
    entry.insert("height".into(), pt(height));
    entry.insert("was".into(), pt(was));
    if let Some((r, c)) = set_by {
        entry.insert("set_by".into(), Value::from(format!("cell{r},{c}")));
        entry.insert("next".into(), pt(table.fit.needs.next(row, now, least)));
        if height > was {
            let above: f64 = now.get(r..row).unwrap_or_default().iter().map(|h| h.height).sum();
            if let Some(Ok(room)) = table.text((r, c)).map(|text| table.room((r, c), text, above + was).0) {
                entry.insert("cut".into(), Value::from(room.cut));
            }
        }
    }
    Value::Object(entry)
}

#[cfg(test)]
mod tests;

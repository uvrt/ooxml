//! Owns: how a reply says how much text fits a place ([`room_into`]: `room` and `cut`, or
//! `no_room` and why), and the rows of a table an edit's text made taller or shorter
//! ([`row_changes`]).
//!
//! Must not: count characters or decide a row's height (`ooxml_slides_layout::room` and
//! `ooxml_drawingml::layout::table`).

use super::{measured_shape, pt, Measuring};
use ooxml_base::pyfmt::fixed6_trimmed;
use ooxml_drawingml::layout::table::{RowHeight, TableNeeds};
use ooxml_slides::Deck;
use ooxml_slides_layout::fit::{fit_table, OneTable};
use ooxml_slides_layout::room::{NoRoom, Room};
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

/// The rows of the table `address` whose height, as PowerPoint draws them, differs between the
/// decks `before` and `after` an edit that wrote the text of `cells`: each with its `height` and
/// what it `was` (points), the cell whose text sets it (`set_by`; none where the row is as tall
/// as stored) and what it would be without that cell (`next`), and where it grew how many
/// characters that cell must lose for the old height (`cut`). `None` where none differs, or it is
/// no table on a slide.
pub(crate) fn row_changes(
    (before, after): (&Deck, &Deck),
    address: &str,
    cells: &[(usize, usize)],
    measuring: Measuring<'_>,
) -> Option<Value> {
    let written: HashSet<(usize, usize)> = cells.iter().copied().collect();
    let (stated, old) = measured_shape(before, address, measuring, |fitting, slide, _, path| {
        let table = fit_table(fitting, slide, path, Some(&written))?;
        Some((table.stated(), table.fit.needs.cells))
    })?;
    measured_shape(after, address, measuring, |fitting, slide, _, path| {
        let table = fit_table(fitting, slide, path, None)?;
        let kept = table.fit.needs.cells.iter();
        let kept = kept.filter(|c| !written.contains(&(c.row, c.column)));
        let was = TableNeeds {
            cells: kept.chain(&old).cloned().collect(),
        };
        changed(&table, &was.heights(&stated))
    })
}

/// The rows of `table` not as tall as they `was`: the first [`ROWS_LISTED`], the rest counted;
/// `None` where there is none.
fn changed(table: &OneTable<'_>, was: &[RowHeight]) -> Option<Value> {
    let stated = table.stated();
    let now = table.fit.needs.heights(&stated);
    let differs = |row: &usize| match (now.get(*row), was.get(*row)) {
        (Some(now), Some(was)) => pt(now.height) != pt(was.height),
        _ => false,
    };
    let rows: Vec<usize> = (0..now.len()).filter(differs).collect();
    let listed = rows.iter().take(ROWS_LISTED);
    let mut out: Vec<Value> = listed
        .filter_map(|&row| Some(row_json(table, row, (&now, was.get(row)?.height), &stated)))
        .collect();
    if rows.len() > ROWS_LISTED {
        out.push(json!({"more": rows.len() - ROWS_LISTED}));
    }
    (!out.is_empty()).then_some(Value::Array(out))
}

/// Row `row` of `table`, its rows `now` so tall, and what it `was`.
fn row_json(table: &OneTable<'_>, row: usize, (now, was): (&[RowHeight], f64), stated: &[f64]) -> Value {
    let mut entry = Map::new();
    entry.insert("row".into(), Value::from(row));
    let Some(RowHeight { height, set_by }) = now.get(row).copied() else {
        return Value::Object(entry);
    };
    entry.insert("height".into(), pt(height));
    entry.insert("was".into(), pt(was));
    if let Some((r, c)) = set_by {
        entry.insert("set_by".into(), Value::from(format!("cell{r},{c}")));
        entry.insert("next".into(), pt(table.fit.needs.next(row, now, stated)));
        if height > was {
            let above: f64 = now.get(r..row).unwrap_or_default().iter().map(|h| h.height).sum();
            if let Some(Ok(room)) = table.text((r, c)).map(|text| table.room((r, c), text, above + was).0) {
                entry.insert("cut".into(), Value::from(room.cut));
            }
        }
    }
    Value::Object(entry)
}

//! Owns: how a reply says how much text fits a place ([`room_into`]: `room` and `cut`, or
//! `no_room` and why), and the rows of a table an edit's text made taller or shorter
//! ([`row_changes`]).
//!
//! Must not: count characters or decide a row's height (`ooxml_slides_layout::room` and
//! `ooxml_drawingml::layout::table`).

use super::{measured_shape, pt, Measuring};
use ooxml_base::pyfmt::fixed6_trimmed;
use ooxml_drawingml::layout::table::{CellNeed, RowHeight, TableNeeds};
use ooxml_slides::Deck;
use ooxml_slides_layout::fit::{fit_table, OneTable};
use ooxml_slides_layout::room::{NoRoom, Room};
use serde_json::{json, Map, Value};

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
    let (stated, old) = measured_shape(before, address, measuring, |fitting, slide, _, path| {
        let table = fit_table(fitting, slide, path, Some(cells))?;
        Some((table.stated(), table.fit.needs.cells))
    })?;
    measured_shape(after, address, measuring, |fitting, slide, _, path| {
        let table = fit_table(fitting, slide, path, None)?;
        let kept = table
            .fit
            .needs
            .cells
            .iter()
            .filter(|c| !cells.contains(&(c.row, c.column)));
        let was = TableNeeds {
            cells: kept.chain(&old).cloned().collect(),
        };
        let rows = changed(&table, &was.heights(&stated));
        (!rows.is_empty()).then(|| listed(rows))
    })
}

/// The first rows of `rows`, the rest counted.
fn listed(mut rows: Vec<Value>) -> Value {
    if rows.len() > ROWS_LISTED {
        let more = rows.len() - ROWS_LISTED;
        rows.truncate(ROWS_LISTED);
        rows.push(json!({ "more": more }));
    }
    Value::Array(rows)
}

/// The rows of `table` not as tall as they `was`.
fn changed(table: &OneTable<'_>, was: &[RowHeight]) -> Vec<Value> {
    let (needs, stated) = (&table.fit.needs, table.stated());
    let now = needs.heights(&stated);
    let mut out = Vec::new();
    for (row, (now, was)) in now.iter().zip(was).enumerate() {
        let (height, old) = (pt(now.height), pt(was.height));
        if height == old {
            continue;
        }
        let mut entry = Map::new();
        entry.insert("row".into(), Value::from(row));
        entry.insert("height".into(), height);
        entry.insert("was".into(), old);
        if let Some((r, c)) = now.set_by {
            entry.insert("set_by".into(), Value::from(format!("cell{r},{c}")));
            let others: Vec<CellNeed> = needs
                .cells
                .iter()
                .filter(|n| (n.row, n.column) != (r, c))
                .cloned()
                .collect();
            let next = TableNeeds { cells: others }.heights(&stated);
            entry.insert("next".into(), next.get(row).map_or(Value::Null, |n| pt(n.height)));
            if now.height > was.height {
                let above: f64 = table.fit.row_heights.get(r..row).unwrap_or_default().iter().sum();
                if let Some(Ok(room)) = table
                    .text((r, c))
                    .map(|text| table.room((r, c), text, above + was.height).0)
                {
                    entry.insert("cut".into(), Value::from(room.cut));
                }
            }
        }
        out.push(Value::Object(entry));
    }
    out
}

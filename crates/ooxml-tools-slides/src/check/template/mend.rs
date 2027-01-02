//! Owns: what gives cells with a fill or lines of their own back to their table's style: one
//! `ppt_edit_table` call ([`call`]) where its rows and columns hold nothing else of their own there, else
//! the call in words ([`words`]).
//!
//! Must not: say which cells depart (`super`).

use ooxml_slides::table::format::Side;
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;

/// A fill, or the line of a side, that a cell states and its style does not give it.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Piece {
    Fill,
    Line(Side),
}

/// One cell's piece, and which of the table's groups it is told in; `None`: a scale's, which stays.
pub(super) struct Own {
    pub(super) at: (usize, usize),
    pub(super) piece: Piece,
    pub(super) group: Option<usize>,
}

impl Own {
    /// Whether a call for `rows`, `columns` and `pieces` takes it off; a line also from the other side of its edge.
    fn taken(&self, rows: &BTreeSet<usize>, columns: &BTreeSet<usize>, pieces: &[Piece]) -> bool {
        let within = |(row, column): (usize, usize), piece: Piece| {
            rows.contains(&row) && columns.contains(&column) && pieces.contains(&piece)
        };
        let (row, column) = self.at;
        let beyond = match self.piece {
            Piece::Fill => None,
            Piece::Line(Side::Top) => row.checked_sub(1).map(|row| ((row, column), Side::Bottom)),
            Piece::Line(Side::Bottom) => Some(((row + 1, column), Side::Top)),
            Piece::Line(Side::Left) => column.checked_sub(1).map(|column| ((row, column), Side::Right)),
            Piece::Line(Side::Right) => Some(((row, column + 1), Side::Left)),
        };
        within(self.at, self.piece) || beyond.is_some_and(|(at, side)| within(at, Piece::Line(side)))
    }
}

/// The call that takes off what `group` of `own` states in `table` of so many rows and columns; `None`
/// where it would take off something else too.
pub(super) fn call(table: &str, group: usize, own: &[Own], (high, wide): (usize, usize)) -> Option<Value> {
    let (mut rows, mut columns, mut pieces) = (BTreeSet::new(), BTreeSet::new(), Vec::new());
    for one in own.iter().filter(|one| one.group == Some(group)) {
        rows.insert(one.at.0);
        columns.insert(one.at.1);
        if !pieces.contains(&one.piece) {
            pieces.push(one.piece);
        }
    }
    let others = own.iter().filter(|one| one.group != Some(group));
    if others.into_iter().any(|one| one.taken(&rows, &columns, &pieces)) {
        return None;
    }
    let mut call = Map::from_iter([
        ("tool".to_owned(), json!("ppt_edit_table")),
        ("target".to_owned(), json!(table)),
        ("action".to_owned(), json!("format_cells")),
    ]);
    // (a call that names none is for all of them)
    for (name, named, all) in [("rows", rows, high), ("columns", columns, wide)] {
        if named.len() < all {
            call.insert(name.to_owned(), json!(named));
        }
    }
    if pieces.contains(&Piece::Fill) {
        call.insert("fill".to_owned(), json!("inherit"));
    } else {
        let border = |side: &str| json!({"side": side, "width": 0, "color": "inherit"});
        let sides = Side::ALL
            .into_iter()
            .filter(|side| pieces.contains(&Piece::Line(*side)));
        let borders: Vec<Value> = if pieces.len() == Side::ALL.len() {
            vec![border("all")]
        } else {
            sides.map(|side| border(side.name())).collect()
        };
        call.insert("borders".to_owned(), Value::from(borders));
    }
    Some(Value::Object(call))
}

/// The same in words, for cells of several tables or spread among others: of a line (`line`) or a fill.
pub(super) fn words(line: bool) -> Value {
    json!(match line {
        true => "ppt_edit_table format_cells borders color inherit, on those cells",
        false => "ppt_edit_table format_cells fill inherit, on those cells",
    })
}

//! Owns: a split (xlsx-agent 0.1.43's `split.parts`, `split_table` and `Split`): a column's
//! text made one row per part, the row's other cells repeated.
//!
//! - **Parts.** A text cell is cut at each line break (`\n`, `\r\n`, `\r`), or with `by` at
//!   each occurrence of that text (case counting); each part is trimmed of white space and an
//!   empty part dropped. A part that comes twice in one cell is kept twice and counted
//!   (`repeated`). A list cell gives its items, each trimmed, the empty ones dropped.
//! - **Rows.** A cell of two or more parts makes that many rows, in their order; one part is
//!   one row, its cell that part; a blank cell (or only separators and white space) is kept
//!   once, its cell blank (`blank`); a cell of another type is kept as it is (`not_text`).
//!   No row is lost.
//! - **Provenance.** A part's sources are its cell's; every other value keeps its own, on each
//!   row made from it, and its fill mark. The split rows have no key column.
//! - **Bounded.** At most [`MAX_HELD`] values before and after.
//!
//! Must not: name a cell's value in an error.

use super::super::query::Count;
use super::pass::{counted, Numeral, Read};
use super::plan::{DeriveError, Stop};
use super::rows::{item_text, RowsTable, MAX_HELD};
use ooxml_base::pystr::py_space;
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};

/// `Split.by` when no `by` is given.
const BY_LINES: &str = "line breaks";

/// What a split did (0.1's `Split`).
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Split {
    column: String,
    by: String,
    rows: usize,
    from_rows: usize,
    split_rows: Count,
    blank: Count,
    not_text: Count,
    repeated: Count,
}

impl Split {
    /// As the reply gives it (0.1's `Split.as_dict`).
    pub(super) fn json(&self) -> Value {
        let mut out = Map::new();
        out.insert("column".into(), Value::from(self.column.as_str()));
        out.insert("by".into(), Value::from(self.by.as_str()));
        out.insert("rows".into(), Value::from(self.rows));
        out.insert("from_rows".into(), Value::from(self.from_rows));
        out.insert("split_rows".into(), self.split_rows.json());
        for (key, count) in [
            ("blank", &self.blank),
            ("not_text", &self.not_text),
            ("repeated", &self.repeated),
        ] {
            if count.count > 0 {
                out.insert(key.into(), count.json());
            }
        }
        Value::Object(out)
    }
}

/// `rows` rows of `width` values, refused past [`MAX_HELD`]; `making` for the rows made.
///
/// # Errors
/// More than [`MAX_HELD`] values.
pub(super) fn held(rows: usize, width: usize, making: bool) -> Result<(), Stop> {
    let held = rows.saturating_mul(width);
    if held <= MAX_HELD {
        return Ok(());
    }
    let what = if making { "a split making" } else { "a split of" };
    Err(DeriveError::new(
        "too_many_cells",
        format!("{what} {held} values, more than {MAX_HELD}: split a smaller table (a derived dataset)"),
        "split",
    )
    .into())
}

/// `text` cut at line breaks (or at `by`), each part trimmed, the empty ones dropped.
pub(super) fn parts(text: &str, by: Option<&str>) -> Vec<String> {
    let pieces: Vec<&str> = match by {
        Some(by) => text.split(by).collect(),
        None => {
            let mut out = Vec::new();
            let mut rest = text;
            while let Some(at) = rest.find(['\r', '\n']) {
                out.push(rest.get(..at).unwrap_or_default());
                let skip = if rest.get(at..).is_some_and(|r| r.starts_with("\r\n")) {
                    2
                } else {
                    1
                };
                rest = rest.get(at + skip..).unwrap_or_default();
            }
            out.push(rest);
            out
        }
    };
    pieces
        .into_iter()
        .map(|p| p.trim_matches(py_space))
        .filter(|p| !p.is_empty())
        .map(str::to_owned)
        .collect()
}

/// A cell's parts: `None` for a cell neither text nor a list.
fn cell_parts(cell: &Read, by: Option<&str>) -> Option<Vec<String>> {
    match cell.t() {
        "text" => Some(parts(cell.v().as_str().unwrap_or_default(), by)),
        "list" => Some(
            cell.v()
                .as_array()
                .into_iter()
                .flatten()
                .map(|item| item_text(item).trim_matches(py_space).to_owned())
                .filter(|p| !p.is_empty())
                .collect(),
        ),
        _ => None,
    }
}

/// A part as the split column's value, named by its cell.
fn part_value(cell: &Read, part: &str, position: u32) -> Read {
    let mut json = cell.json.clone();
    json.remove("issue");
    if part.is_empty() {
        json.insert("v".into(), Value::Null);
        json.insert("t".into(), Value::from("blank"));
    } else {
        json.insert("v".into(), Value::from(part));
        json.insert("t".into(), Value::from("text"));
    }
    Read {
        json,
        row: position,
        cleaned: cell.cleaned,
        unmatched: false,
        number: Numeral::Pass,
    }
}

/// `table`'s rows with column `target` made a row per part (0.1's `split_table` on rows
/// read), its fill marks kept; what the split did. `by` the text between parts (`None`:
/// line breaks).
///
/// # Errors
/// More than [`MAX_HELD`] values made.
pub(super) fn split(table: RowsTable, target: usize, by: Option<&str>) -> Result<(RowsTable, Split), Stop> {
    let width = table.columns.len();
    let from_rows = table.rows.len();
    let mut rows: Vec<Vec<Read>> = Vec::new();
    let mut sources = Vec::new();
    let mut marks = HashMap::new();
    let (mut cut, mut blank, mut not_text, mut repeated) =
        (Count::default(), Count::default(), Count::default(), Count::default());
    for (i, (row, held)) in table.rows.into_iter().zip(table.sources).enumerate() {
        let Some(cell) = row.get(target).cloned() else {
            continue;
        };
        let pieces: Vec<Option<String>> = match cell_parts(&cell, by) {
            None => {
                counted(if cell.t() == "blank" { &mut blank } else { &mut not_text }, cell.a());
                vec![None]
            }
            Some(found) if found.is_empty() => {
                counted(&mut blank, cell.a());
                vec![Some(String::new())]
            }
            Some(found) => {
                if found.len() > 1 {
                    counted(&mut cut, cell.a());
                }
                let again = found.len() - found.iter().collect::<HashSet<_>>().len();
                if again > 0 {
                    repeated.count += again - 1;
                    counted(&mut repeated, cell.a());
                }
                found.into_iter().map(Some).collect()
            }
        };
        for piece in pieces {
            let position = rows.len() + 1;
            let at = u32::try_from(position).unwrap_or(u32::MAX);
            let mut made: Vec<Read> = row.iter().map(|v| Read { row: at, ..v.clone() }).collect();
            if let (Some(piece), Some(slot)) = (piece, made.get_mut(target)) {
                *slot = part_value(&cell, &piece, at);
            }
            rows.push(made);
            sources.push(held.clone());
            for o in 0..width {
                if let Some(mark) = table.marks.get(&(i + 1, o)) {
                    marks.insert((position, o), mark.clone());
                }
            }
        }
    }
    held(rows.len(), width, true)?;
    let made = Split {
        column: table.columns.get(target).cloned().unwrap_or_default(),
        by: by.unwrap_or(BY_LINES).to_owned(),
        rows: rows.len(),
        from_rows,
        split_rows: cut,
        blank,
        not_text,
        repeated,
    };
    let table = RowsTable {
        rows,
        sources,
        keys: 0,
        marks,
        ..table
    };
    Ok((table, made))
}

#[cfg(test)]
mod tests {
    // Tests may unwrap and index (docs/architecture/README.md, section 2.5).
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::parts;

    #[test]
    fn parts_are_cut_trimmed_and_empty_ones_dropped() {
        assert_eq!(parts("Ann\r\nBo\rCy\n\n Di ", None), ["Ann", "Bo", "Cy", "Di"]);
        assert_eq!(parts("Ann;;Bo; ", Some(";")), ["Ann", "Bo"]);
        assert_eq!(parts("a\u{1c}", Some(";")), ["a"]);
        assert!(parts(" \n ", None).is_empty());
    }
}

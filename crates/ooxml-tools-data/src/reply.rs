//! Owns: how the data tools write what they found -- a value as JSON ([`cell`]), where an
//! answer comes from (`from`: [`from`]; the dataset brief's word), how columns were read
//! ([`readings`]), a page's budget ([`budget`]) and its cursor ([`Cursor`]), and why an
//! export did not read, without a host path ([`data_why`]).
//!
//! Must not: run a query, or name a host path or the cache directory.

use crate::session::Opened;
use ooxml_data::query::Cell;
use ooxml_data::{ColumnReading, DataError};
use ooxml_tools::{Limits, Refusal, ToolError, TryCall, WayOut};
use serde_json::{Map, Value};

/// The characters a reply keeps for its envelope, its summary and its warnings.
pub(crate) const MARGIN: usize = 2_000;

/// The characters of a content key a reply gives: enough to tell two exports apart.
const KEY_CHARS: usize = 16;

/// The characters a page's data may take under `limits`.
pub(crate) fn budget(limits: &Limits) -> usize {
    limits.result_chars.saturating_sub(MARGIN).max(1_000)
}

/// The characters `value` takes as the model is sent it.
pub(crate) fn size(value: &Value) -> usize {
    ooxml_tools::python_chars(value)
}

/// The mark a text cut in a reply ends with, after its first characters (the store keeps
/// it whole).
pub(crate) const CUT_MARK: char = '…';

/// `cell` as JSON: numbers and bools as they are, dates and times ISO, blanks `null`, text at
/// most `text_chars` characters, a longer one cut there and marked [`CUT_MARK`] (`cut`
/// counts the texts cut).
pub(crate) fn cell(cell: &Cell, text_chars: usize, cut: &mut usize) -> Value {
    match cell {
        Cell::Blank => Value::Null,
        Cell::Bool(b) => Value::Bool(*b),
        Cell::Int(n) => Value::from(*n),
        Cell::Float(x) if x.is_finite() => Value::from(*x),
        Cell::Text(t) if t.chars().nth(text_chars).is_some() => {
            *cut += 1;
            let mut kept: String = t.chars().take(text_chars).collect();
            kept.push(CUT_MARK);
            Value::from(kept)
        }
        other => Value::from(other.text()),
    }
}

/// How `readings`' columns were read, by column (`table/column` for another table than
/// `table`): only what a reading said.
pub(crate) fn readings(readings: &[ColumnReading], table: Option<&str>) -> Map<String, Value> {
    readings
        .iter()
        .filter_map(|r| {
            let value = serde_json::to_value(r)
                .ok()
                .filter(|v| v.as_object().is_some_and(|o| !o.is_empty()))?;
            let name = match table {
                Some(t) if t == r.table => r.column.clone(),
                _ => format!("{}/{}", r.table, r.column),
            };
            Some((name, value))
        })
        .collect()
}

/// The start (16 hex digits) of an export's content key, as replies give it: the store's
/// key, the BLAKE3 hash of how the export was read (its recipe: format, header, delimiter,
/// decimal mark, date order, the user's locale, readings, and the reading rules' version) and
/// of its bytes as read (a zip member's inflated, a `.zst`'s decompressed). One file read two
/// ways, or by another version's rules, has another key; a dataset's provenance gives it
/// whole. It is neither the name the file is registered under nor its SHA-256: a kept
/// dataset's provenance and `data_open` give that as `registered_key`, where the application
/// registered the file with one.
pub(crate) fn key(opened: &Opened) -> String {
    opened.key.chars().take(KEY_CHARS).collect()
}

/// The user's locale an export was read with, when one was given: its import's, which is
/// its own registration's, else the host's (`DataSession::import`).
fn locale_of(opened: &Opened) -> Option<String> {
    opened.import.user_locale.as_ref().map(|l| l.language.to_string())
}

/// Where an answer about `table` of `opened` comes from: the file (its registered name, or
/// its zip's and member's), the table, its rows, the content key, the user's locale it was
/// read with when one was given, and how its columns were read.
pub(crate) fn from(opened: &Opened, table: &str, rows: u64, column_readings: &[ColumnReading]) -> Value {
    let mut out = Map::new();
    out.insert("file".into(), Value::from(opened.export.as_str()));
    out.insert("table".into(), Value::from(table));
    out.insert("rows".into(), Value::from(rows));
    out.insert("key".into(), Value::from(key(opened)));
    if let Some(tag) = locale_of(opened) {
        out.insert("locale".into(), Value::from(tag));
    }
    let read = readings(column_readings, Some(table));
    if !read.is_empty() {
        out.insert("readings".into(), Value::Object(read));
    }
    Value::Object(out)
}

/// Where an answer about all of `opened` comes from (a search's): the file, the content
/// key, the user's locale when the host gave one, and how the answer's columns were read
/// (`table/column`).
pub(crate) fn export_from(opened: &Opened, column_readings: &[ColumnReading]) -> Value {
    let mut out = Map::new();
    out.insert("file".into(), Value::from(opened.export.as_str()));
    out.insert("key".into(), Value::from(key(opened)));
    if let Some(tag) = locale_of(opened) {
        out.insert("locale".into(), Value::from(tag));
    }
    let read = readings(column_readings, None);
    if !read.is_empty() {
        out.insert("readings".into(), Value::Object(read));
    }
    Value::Object(out)
}

/// The first `items` that fit in `room` characters, each taking `size` of it (one at least,
/// so a page is never empty while there is something to give); and whether the room
/// stopped them (items were left).
pub(crate) fn fitting<T>(
    items: impl IntoIterator<Item = T>,
    room: usize,
    size: impl Fn(&T) -> usize,
) -> (Vec<T>, bool) {
    let (mut taken, mut used) = (Vec::new(), 0);
    for item in items {
        let n = size(&item);
        if !taken.is_empty() && used + n > room {
            return (taken, true);
        }
        used += n;
        taken.push(item);
    }
    (taken, false)
}

/// The rows that fit in `room` characters, each given with the texts cut in it: the rows,
/// whether the room stopped them, and the texts cut in those given.
pub(crate) fn fit_rows(rows: impl IntoIterator<Item = (Value, usize)>, room: usize) -> (Vec<Value>, bool, usize) {
    let (taken, by_chars) = fitting(rows, room, |(v, _)| size(v) + 2);
    let texts = taken.iter().map(|(_, n)| n).sum();
    (taken.into_iter().map(|(v, _)| v).collect(), by_chars, texts)
}

/// Why an export did not read, in words that name no host path.
pub(crate) fn data_why(error: &DataError) -> String {
    match error {
        DataError::Io { source, .. } if source.kind() == std::io::ErrorKind::InvalidData => source.to_string(),
        DataError::Io { source, .. } => format!("the data cache could not be read or written ({})", source.kind()),
        DataError::Corrupt { why, .. } => format!("a cached store is damaged ({why}): open the export again"),
        other => other.to_string(),
    }
}

/// A page's cursor: `q<offset>-<digest of the call without its cursor>`, so a cursor is
/// taken back only by the call that gave it.
pub(crate) struct Cursor {
    digest: String,
}

impl Cursor {
    /// The cursors of the call `arguments` (its `cursor` left out).
    pub(crate) fn of(arguments: &Map<String, Value>) -> Self {
        let mut rest = arguments.clone();
        rest.shift_remove("cursor");
        // FNV-1a over the call's compact JSON: a check, not a secret.
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in ooxml_tools::compact(&Value::Object(rest)).bytes() {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        }
        Self {
            digest: format!("{:06x}", hash & 0xff_ffff),
        }
    }

    /// The cursor of the page from `offset`.
    pub(crate) fn at(&self, offset: u64) -> String {
        format!("q{offset}-{}", self.digest)
    }

    /// The offset `cursor` names (`None`: no cursor).
    ///
    /// # Errors
    /// A cursor this call did not give: the way out is `first`, the call for the first page.
    pub(crate) fn read(&self, cursor: Option<&str>, first: TryCall) -> Result<Option<u64>, ToolError> {
        let Some(cursor) = cursor.filter(|c| !c.is_empty()) else {
            return Ok(None);
        };
        let offset = cursor
            .strip_prefix('q')
            .and_then(|rest| rest.split_once('-'))
            .filter(|(_, digest)| *digest == self.digest)
            .and_then(|(offset, _)| offset.parse::<u64>().ok());
        offset.map(Some).ok_or_else(|| {
            ToolError::refusal(
                Refusal::InvalidArguments,
                format!("cursor {cursor:?} is not one this call gave: give a page's next_cursor with the same call"),
                WayOut::call(first),
            )
            .at("cursor")
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_cursor_is_taken_back_by_its_own_call_only() {
        let call = json!({"export": "a.csv", "limit": 2})
            .as_object()
            .cloned()
            .unwrap_or_default();
        let cursor = Cursor::of(&call);
        let given = cursor.at(4);
        let first = TryCall {
            tool: "data_query".into(),
            arguments: call.clone(),
            fill: Vec::new(),
        };
        assert_eq!(cursor.read(Some(&given), first.clone()).ok(), Some(Some(4)));
        let mut with_cursor = call.clone();
        with_cursor.insert("cursor".into(), json!(given));
        assert_eq!(Cursor::of(&with_cursor).at(4), given);
        let other = json!({"export": "b.csv", "limit": 2})
            .as_object()
            .cloned()
            .unwrap_or_default();
        let refused = Cursor::of(&other).read(Some(&given), first).unwrap_err();
        assert_eq!(refused.field(), Some("cursor"));
        assert!(refused.way_out().and_then(|w| w.try_call()).is_some());
    }

    #[test]
    fn texts_past_the_limit_are_cut_and_counted() {
        let mut cut = 0;
        assert_eq!(cell(&Cell::Text("abcdef".into()), 3, &mut cut), json!("abc…"));
        assert_eq!(cell(&Cell::Text("abc".into()), 3, &mut cut), json!("abc"));
        assert_eq!(cell(&Cell::Blank, 3, &mut cut), Value::Null);
        assert_eq!(cell(&Cell::Date(0), 3, &mut cut), json!("1970-01-01"));
        assert_eq!(cut, 1);
    }
}

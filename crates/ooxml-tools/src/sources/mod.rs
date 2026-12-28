//! Owns: the values a source holds and the rows a call's source names, whatever format they
//! came from (ooxml-edit's `sources.Rows`: a dataset `d:<id>`, a run of its rows, or a table
//! of another open document `t:<name>`), as the host resolved them ([`SourceRows`]: the
//! columns, their type labels, the values as [`Cell`]s, each value's own sources, and where
//! they came from); what a call reads of them: a column by its name ([`SourceRows::column`]),
//! a value named for a message ([`SourceRows::where_is`]), a value as a cell's text
//! ([`label`]), a column's values' provenance ([`SourceRows::provenance`]); a date
//! pattern ([`date_pattern`]); and rows placed as a table's text ([`placed`], [`Placed`]).
//!
//! The host resolves and qualifies a source and hands the rows over with the call, keyed by
//! the value as the call gives it ([`Sources`]); a source it could not resolve comes the same
//! way, refused ([`SourceRefused`]).
//!
//! Must not: resolve a source (the host's datasets and other documents do), or know a
//! format.

mod label;
mod number;
mod pattern;
mod placed;
mod qualify;
mod writes;

pub use label::{date_value, label, moment_key, same_number, what, what_or_blank};
pub use number::{earlier_label, number_text, percent_text};
pub use pattern::{date_pattern, pattern_problem, DatePattern, TOKENS, TOKENS_TEXT};
pub use placed::{first_rows, placed, thousands, Placed};
pub use qualify::{doc_order, is_handle, qualified, qualify, Prefixes};
pub use writes::{ValueAt, ValueWritten, WritesValues};

use crate::{ErrorCode, GivenCall, Refusal, ToolError, WayOut};
use ooxml_base::pyfmt::repr_str;
use ooxml_base::pystr::casefold;
use serde_json::{Map, Value};

/// 1970-01-01's serial in the 1900 date system (its day 0 is 1899-12-30).
const EPOCH_1900: i64 = 25_569;

/// A calendar day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Day {
    /// The year.
    pub year: i32,
    /// The month, 1-12.
    pub month: u32,
    /// The day, 1-31.
    pub day: u32,
}

impl Day {
    /// The day, where it exists.
    #[must_use]
    pub fn new(year: i32, month: u32, day: u32) -> Option<Day> {
        let days = match month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
            2 => 28,
            _ => return None,
        };
        ((1..=9999).contains(&year) && (1..=days).contains(&day)).then_some(Day { year, month, day })
    }

    /// Monday 0 to Sunday 6 (Python's `date.weekday()`).
    #[must_use]
    pub fn weekday(self) -> usize {
        usize::try_from((self.days() + 3).rem_euclid(7)).unwrap_or(0)
    }

    /// Days since 1970-01-01 (a Thursday), proleptic Gregorian.
    fn days(self) -> i64 {
        let y = i64::from(self.year) - i64::from(self.month <= 2);
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let m = i64::from(self.month);
        let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + i64::from(self.day) - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    }

    /// The day's serial number in the 1900 date system (ooxml-edit's `dates.serial`), as
    /// Office keeps a date cell; `None` before 1 March 1900 (serial 61), where that system
    /// counts a 29 February 1900 that did not exist.
    #[must_use]
    pub fn serial(self) -> Option<i64> {
        let serial = self.days() + EPOCH_1900;
        (serial >= 61).then_some(serial)
    }

    /// The day a 1900-system serial names (from 61, 1 March 1900), where it is one.
    #[must_use]
    pub fn of_serial(serial: i64) -> Option<Day> {
        if serial < 61 {
            return None;
        }
        // civil from days since 1970-01-01
        let z = serial - EPOCH_1900 + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = doy - (153 * mp + 2) / 5 + 1;
        let month = if mp < 10 { mp + 3 } else { mp - 9 };
        let year = yoe + era * 400 + i64::from(month <= 2);
        Day::new(
            i32::try_from(year).ok()?,
            u32::try_from(month).ok()?,
            u32::try_from(day).ok()?,
        )
    }
}

/// A time of day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Clock {
    /// The hour, 0-23.
    pub hour: u32,
    /// The minute.
    pub minute: u32,
    /// The second.
    pub second: u32,
    /// The microsecond.
    pub micro: u32,
}

impl Clock {
    /// The time, where it exists.
    #[must_use]
    pub fn new(hour: u32, minute: u32, second: u32, micro: u32) -> Option<Clock> {
        (hour < 24 && minute < 60 && second < 60 && micro < 1_000_000).then_some(Clock {
            hour,
            minute,
            second,
            micro,
        })
    }
}

/// One value of a source, as the host hands it over.
#[derive(Debug, Clone, PartialEq)]
pub enum Cell {
    /// A blank (`None`).
    Blank,
    /// Text.
    Text(String),
    /// A logical value.
    Bool(bool),
    /// A whole number, its digits as Python writes them.
    Int(String),
    /// A finite number with a fraction or an exponent.
    Float(f64),
    /// A date.
    Date(Day),
    /// A date and a time of day.
    DateTime(Day, Clock),
    /// A time of day.
    Time(Clock),
    /// Anything else, as a message names its kind (`a Decimal`, `not a finite number`).
    Other(String),
}

impl Cell {
    /// A value as the host writes one in JSON: `null`, a logical value, a number, text,
    /// `{"date": [y, m, d]}`, `{"datetime": [y, m, d, h, min, s, us]}`, `{"time": [h, min,
    /// s, us]}`, `{"int": "digits"}` (a whole number past 64 bits) or `{"other": kind}`.
    #[must_use]
    pub fn from_json(value: &Value) -> Option<Cell> {
        Some(match value {
            Value::Null => Cell::Blank,
            Value::Bool(b) => Cell::Bool(*b),
            Value::String(s) => Cell::Text(s.clone()),
            Value::Number(n) if n.is_i64() || n.is_u64() => Cell::Int(n.to_string()),
            Value::Number(n) => Cell::Float(n.as_f64()?),
            Value::Object(map) => {
                let (kind, given) = map.iter().next()?;
                let numbers = || -> Option<Vec<u32>> {
                    given
                        .as_array()?
                        .iter()
                        .map(|n| n.as_u64().and_then(|n| u32::try_from(n).ok()))
                        .collect()
                };
                match kind.as_str() {
                    "date" => match numbers()?.as_slice() {
                        [y, m, d] => Cell::Date(Day::new(i32::try_from(*y).ok()?, *m, *d)?),
                        _ => return None,
                    },
                    "datetime" => match numbers()?.as_slice() {
                        [y, m, d, h, min, s, us] => Cell::DateTime(
                            Day::new(i32::try_from(*y).ok()?, *m, *d)?,
                            Clock::new(*h, *min, *s, *us)?,
                        ),
                        _ => return None,
                    },
                    "time" => match numbers()?.as_slice() {
                        [h, min, s, us] => Cell::Time(Clock::new(*h, *min, *s, *us)?),
                        _ => return None,
                    },
                    "int" => Cell::Int(given.as_str()?.to_owned()),
                    "other" => Cell::Other(given.as_str()?.to_owned()),
                    _ => return None,
                }
            }
            Value::Array(_) => return None,
        })
    }

    /// The value as the host writes one in JSON ([`Cell::from_json`] reads it back).
    #[must_use]
    pub fn to_json(&self) -> Value {
        let day = |d: &Day| vec![Value::from(d.year), Value::from(d.month), Value::from(d.day)];
        let clock = |c: &Clock| {
            vec![
                Value::from(c.hour),
                Value::from(c.minute),
                Value::from(c.second),
                Value::from(c.micro),
            ]
        };
        let one = |kind: &str, value: Value| Value::Object(std::iter::once((kind.to_owned(), value)).collect());
        match self {
            Cell::Blank => Value::Null,
            Cell::Text(t) => Value::from(t.as_str()),
            Cell::Bool(b) => Value::Bool(*b),
            Cell::Int(digits) => digits
                .parse::<i64>()
                .map(Value::from)
                .or_else(|_| digits.parse::<u64>().map(Value::from))
                .unwrap_or_else(|_| one("int", Value::from(digits.as_str()))),
            Cell::Float(f) => serde_json::Number::from_f64(*f).map_or(Value::Null, Value::Number),
            Cell::Date(d) => one("date", Value::from(day(d))),
            Cell::DateTime(d, c) => one("datetime", Value::from([day(d), clock(c)].concat())),
            Cell::Time(c) => one("time", Value::from(clock(c))),
            Cell::Other(kind) => one("other", Value::from(kind.as_str())),
        }
    }

    /// Whether the value is a blank or empty text (`value is None or value == ""`).
    #[must_use]
    pub fn is_blank(&self) -> bool {
        match self {
            Cell::Blank => true,
            Cell::Text(t) => t.is_empty(),
            _ => false,
        }
    }
}

/// The rows a source named, as the host resolved them (ooxml-edit's `Rows`).
#[derive(Debug, Clone, PartialEq)]
pub struct SourceRows {
    /// The source as the call gives it (`t:stock`, `d:sales/#2:#5`): what the call is
    /// looked up by.
    pub given: String,
    /// The source as resolved (`d:sales/#2:#5`, `d2/t:stock`).
    pub address: String,
    /// The columns' names.
    pub columns: Vec<String>,
    /// The columns' type labels (`date`, `datetime`, `time`, ...), where the source has them.
    pub types: Option<Vec<Option<String>>>,
    /// The values, row by row.
    pub rows: Vec<Vec<Cell>>,
    /// Each value's own sources (a workbook's cells), where the source has them.
    pub sources: Option<Vec<Vec<Vec<String>>>>,
    /// The host's handle of the document the values came from (`d2`).
    pub doc: Option<String>,
    /// That document's name (`stock.xlsx`).
    pub name: Option<String>,
    /// Its version the values are of.
    pub version: Option<i64>,
    /// Whether it has changed since (a dataset), or the values came from invalidated caches.
    pub stale: bool,
    /// The formula caches the values were read from, counted by status.
    pub cache: Option<Map<String, Value>>,
    /// What the call's reply says of the values, after the tool's own warnings (a workbook's
    /// values its declared rules cleaned).
    pub warnings: Vec<String>,
    /// The rows read by a key near the one given (`7` for `007`), where they were.
    pub near: Option<NearRead>,
}

/// Rows, or one value of them, read by a key near the one an address gives
/// ([`crate::keys::near`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NearRead {
    /// The address with the row's own key: what a document keeps, so that reading it again
    /// takes the same row or none.
    pub address: String,
    /// What the call's reply says of it ([`crate::keys::near_note`]).
    pub note: String,
}

impl SourceRows {
    /// One source's rows as a host hands them over in JSON: `{"given", "address",
    /// "columns", "types", "rows", "sources", "doc", "name", "version", "stale", "cache"}`,
    /// values as [`Cell`] reads them; `None` for anything else.
    pub fn from_json(value: &Value) -> Option<SourceRows> {
        let text = |name: &str| -> Option<Option<String>> {
            match value.get(name) {
                None | Some(Value::Null) => Some(None),
                Some(found) => Some(Some(found.as_str()?.to_owned())),
            }
        };
        let strings = |found: &Value| -> Option<Vec<String>> {
            found
                .as_array()?
                .iter()
                .map(|s| s.as_str().map(str::to_owned))
                .collect()
        };
        let columns = strings(value.get("columns")?)?;
        let rows = value
            .get("rows")?
            .as_array()?
            .iter()
            .map(|row| row.as_array()?.iter().map(Cell::from_json).collect())
            .collect::<Option<Vec<Vec<Cell>>>>()?;
        let types = match value.get("types") {
            None | Some(Value::Null) => None,
            Some(found) => Some(
                found
                    .as_array()?
                    .iter()
                    .map(|t| match t {
                        Value::Null => Some(None),
                        other => other.as_str().map(|s| Some(s.to_owned())),
                    })
                    .collect::<Option<Vec<_>>>()?,
            ),
        };
        let sources = match value.get("sources") {
            None | Some(Value::Null) => None,
            Some(found) => Some(
                found
                    .as_array()?
                    .iter()
                    .map(|row| row.as_array()?.iter().map(strings).collect())
                    .collect::<Option<Vec<Vec<Vec<String>>>>>()?,
            ),
        };
        Some(SourceRows {
            given: value.get("given")?.as_str()?.to_owned(),
            address: value.get("address")?.as_str()?.to_owned(),
            columns,
            types,
            rows,
            sources,
            doc: text("doc")?,
            name: text("name")?,
            version: value.get("version").and_then(Value::as_i64),
            stale: value.get("stale").and_then(Value::as_bool).unwrap_or(false),
            cache: value.get("cache").and_then(Value::as_object).cloned(),
            warnings: Vec::new(),
            near: None,
        })
    }

    /// Where the values came from, for a result, never the values (`Rows.describe`).
    #[must_use]
    pub fn describe(&self) -> Map<String, Value> {
        let mut out = Map::new();
        out.insert("source".into(), Value::String(self.address.clone()));
        out.insert("doc".into(), self.doc.clone().map_or(Value::Null, Value::String));
        out.insert("version".into(), self.version.map_or(Value::Null, Value::from));
        if self.stale {
            out.insert("stale".into(), Value::Bool(true));
        }
        if let Some(cache) = self.cache.as_ref().filter(|c| !c.is_empty()) {
            out.insert("cache".into(), Value::Object(cache.clone()));
        }
        out
    }

    /// The position of the column `name`: exactly, else the one equal case aside;
    /// `not_found` with the columns there are (`Rows.column`).
    ///
    /// # Errors
    /// No such column.
    pub fn column(&self, name: &str, field: &str, retry: &dyn GivenCall) -> Result<usize, ToolError> {
        if let Some(k) = self.columns.iter().position(|c| c == name) {
            return Ok(k);
        }
        let folded = casefold(name);
        let found: Vec<usize> = self
            .columns
            .iter()
            .enumerate()
            .filter(|(_, c)| casefold(c) == folded)
            .map(|(k, _)| k)
            .collect();
        if let [one] = found.as_slice() {
            return Ok(*one);
        }
        Err(ToolError::refusal(
            Refusal::NotFound,
            format!("{} has no column {}", self.address, repr_str(name)),
            WayOut::names(self.columns.iter().cloned()).unwrap_or_else(|| retry.way_out()),
        )
        .at(field))
    }

    /// The column's type label, where it has one (`Rows.type`).
    #[must_use]
    pub fn type_of(&self, column: usize) -> Option<&str> {
        self.types.as_ref()?.get(column)?.as_deref()
    }

    /// One value named for a message: its sources (the first two), else its place in the
    /// source, row from 1 (`Rows.where`).
    #[must_use]
    pub fn where_is(&self, row: usize, column: usize) -> String {
        let name = repr_str(self.columns.get(column).map_or("", String::as_str));
        let found = self
            .sources
            .as_ref()
            .and_then(|s| s.get(row)?.get(column))
            .filter(|s| !s.is_empty());
        match found {
            Some(found) => {
                let mut shown = found.iter().take(2).cloned().collect::<Vec<_>>().join(", ");
                if found.len() > 2 {
                    shown.push_str(&format!(" and {} more", found.len() - 2));
                }
                format!("{shown} (row {} of {}, column {name})", row + 1, self.address)
            }
            None => format!("row {} of {}, column {name}", row + 1, self.address),
        }
    }

    /// Where a column's values at `rows` (from 0, in the order placed) came from: the
    /// column, the rows (from 1, runs as `1-4`) and their sources, each once, written as
    /// `merge` writes a run of them (`Rows.provenance`, `merged`).
    #[must_use]
    pub fn provenance(&self, column: usize, rows: &[usize], merge: &dyn SourceMerge) -> Map<String, Value> {
        let mut out = Map::new();
        out.insert(
            "column".into(),
            Value::String(self.columns.get(column).cloned().unwrap_or_default()),
        );
        out.insert("rows".into(), Value::String(runs(rows)));
        if let Some(sources) = &self.sources {
            let mut seen = Vec::<String>::new();
            for row in rows {
                for source in sources.get(*row).and_then(|r| r.get(column)).into_iter().flatten() {
                    if !seen.contains(source) {
                        seen.push(source.clone());
                    }
                }
            }
            let merged = if seen.is_empty() { seen } else { merge.merge(self, seen) };
            out.insert("sources".into(), Value::from(merged));
        }
        out
    }

    /// The value at `row`, `column`.
    #[must_use]
    pub fn value(&self, row: usize, column: usize) -> &Cell {
        self.rows.get(row).and_then(|r| r.get(column)).unwrap_or(&Cell::Blank)
    }
}

/// A run of a source's own addresses written compactly by the format of the document they
/// are in (ooxml-edit's `DocumentFormat.merge_sources`: a workbook writes `G!A2`, `G!A3`,
/// `G!A4` as `G!A2:A4`): the one way a reply, a record or a fact says where values came
/// from. The host gives it; [`Unmerged`] writes them as they are.
pub trait SourceMerge {
    /// `sources` (each once, in order, at least one) of `rows`, as their format writes them.
    fn merge(&self, rows: &SourceRows, sources: Vec<String>) -> Vec<String>;
}

/// Sources written as they are: no format merges them.
#[derive(Debug, Clone, Copy, Default)]
pub struct Unmerged;

impl SourceMerge for Unmerged {
    fn merge(&self, _rows: &SourceRows, sources: Vec<String>) -> Vec<String> {
        sources
    }
}

/// The host's refusal of a source it resolved to no rows (an unknown dataset), which the
/// tool words with what its document says of the value (the docx format's `source_hint`);
/// or of one value a reference at `field` names (a cell's `from`), as the host words it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceRefused {
    /// The source as the call gives it.
    pub given: String,
    /// The host's message.
    pub message: String,
    /// The host's options (the datasets there are).
    pub options: Vec<String>,
    /// The argument naming one value refused (`cells[2].from`); `None` for the call's own
    /// `from`.
    pub field: Option<String>,
    /// The host's code for a value refused (`not_found` unless it said another).
    pub code: ErrorCode,
    /// What the refusal says besides (a resolver's `{"code": "no_key_column"}`).
    pub details: Map<String, Value>,
}

impl SourceRefused {
    /// The host's refusal as the call's: in its words, code and details, at its argument
    /// (the value's, else `from`), its options the way out (else the call made again).
    #[must_use]
    pub fn refusal(&self, retry: &dyn GivenCall) -> ToolError {
        let field = self.field.clone().unwrap_or_else(|| "from".to_owned());
        let error = match self.code {
            ErrorCode::Refusal(code) => ToolError::refusal(
                code,
                self.message.clone(),
                WayOut::names(self.options.iter().cloned()).unwrap_or_else(|| retry.way_out()),
            ),
            ErrorCode::Failure(code) => ToolError::failure(code, self.message.clone()),
        };
        self.details
            .iter()
            .fold(error, |error, (key, value)| error.with_detail(key, value.clone()))
            .at(field)
    }
}

/// The refusal of a source the host handed no rows for (at `field`): a dataset as
/// ooxml-edit's session refuses an unknown one, anything else as a source naming nothing.
#[must_use]
pub fn no_rows(given: &str, field: &str, retry: &dyn GivenCall) -> ToolError {
    let message = if given.starts_with("d:") {
        let id = given.trim_start_matches("d:");
        let id = id.split(['/', '[']).next().unwrap_or(id);
        format!("no dataset d:{id}")
    } else {
        format!("no rows for {}", repr_str(given))
    };
    ToolError::refusal(Refusal::NotFound, message, retry.way_out()).at(field)
}

/// The sources a call names, as the host resolved them: their rows, or its refusals.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sources {
    /// The rows of each source resolved.
    pub rows: Vec<SourceRows>,
    /// The sources refused.
    pub refused: Vec<SourceRefused>,
}

impl Sources {
    /// The sources a host hands over as JSON: a list, each as [`SourceRows::list_from_json`]
    /// reads one, or `{"given", "refused": {"message", "options"}}` (and a value's
    /// `"field"`, and `"code"` in the refusal); `None` for anything else.
    #[must_use]
    pub fn from_json(value: &Value) -> Option<Sources> {
        let mut out = Sources::default();
        for item in value.as_array()? {
            match item.get("refused") {
                Some(refused) => out.refused.push(SourceRefused {
                    given: item.get("given")?.as_str()?.to_owned(),
                    message: refused.get("message")?.as_str()?.to_owned(),
                    options: refused
                        .get("options")
                        .and_then(Value::as_array)
                        .map(|o| o.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect())
                        .unwrap_or_default(),
                    field: match item.get("field") {
                        None | Some(Value::Null) => None,
                        Some(field) => Some(field.as_str()?.to_owned()),
                    },
                    code: match refused.get("code") {
                        None | Some(Value::Null) => ErrorCode::Refusal(Refusal::NotFound),
                        Some(code) => {
                            let code = code.as_str()?;
                            *ErrorCode::ALL.iter().find(|c| c.as_str() == code)?
                        }
                    },
                    details: refused
                        .get("details")
                        .and_then(Value::as_object)
                        .cloned()
                        .unwrap_or_default(),
                }),
                None => out.rows.push(SourceRows::from_json(item)?),
            }
        }
        Some(out)
    }
}

/// Rows from 0 as runs from 1 (`1-4,7`), as ooxml-edit's `runs` writes them.
#[must_use]
pub fn runs(rows: &[usize]) -> String {
    let mut spans: Vec<(usize, usize)> = Vec::new();
    for row in rows {
        match spans.last_mut() {
            Some((_, end)) if *row == *end + 1 => *end = *row,
            _ => spans.push((*row, *row)),
        }
    }
    spans
        .iter()
        .map(|(start, end)| {
            if start == end {
                (start + 1).to_string()
            } else {
                format!("{}-{}", start + 1, end + 1)
            }
        })
        .collect::<Vec<_>>()
        .join(",")
}

#[cfg(test)]
mod tests;

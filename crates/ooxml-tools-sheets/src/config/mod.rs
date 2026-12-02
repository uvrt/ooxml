//! The application's configuration of the workbook format, never a model's (xlsx-agent
//! 0.1.43's `format(...)`, `declare(session, ...)`, `policy(session, ...)` and
//! `narrow(session, ...)`): its tables declared ([`declarations`]), its write policy
//! ([`policy`]) and its reader's settings ([`Reader`]), each checked for its form as 0.1
//! checks it -- the same codes, paths, messages and valid options -- and held as typed values
//! for the ports that apply them to a workbook (E2: declarations; E5: the policy).
//!
//! Owns: the forms and their refusals ([`ConfigError`]).
//!
//! Must not: look into a workbook. Whether a sheet, table or column a declaration or policy
//! names is there is the workbook's to say when it is applied.

mod declare;
mod policy;
mod rules;

pub use declare::{declarations, Declared, FieldSpec, HiddenSheets, TableSpec, TableType};
pub use policy::{policy, TableEntry, WritePolicy};
pub use rules::{Clean, CleanOn, RedactTerms};

use ooxml_base::pystr::casefold;
use ooxml_tools::close_matches;
use serde_json::Value;

/// A configuration refused: `code` says why (`bad_declaration`, `bad_rows`, `bad_policy`...),
/// `path` where (`tables[0].fields[2].header`, `cells[2]`), `message` the whole refusal as
/// 0.1 words it (`declaration tables[0].sheets: ...`), `valid_options` what would do instead.
/// It names paths and what the configuration gave, never a cell's content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigError {
    /// Why.
    pub code: String,
    /// Where, in the configuration.
    pub path: String,
    /// The refusal, whole.
    pub message: String,
    /// What would do instead.
    pub valid_options: Vec<String>,
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ConfigError {}

/// The reader's settings (`format(grouping=..., local_dates=...)`): text that looks like a
/// number with the locale's grouping read as one (on), and text dates in the locale's date
/// order read as dates (off: ISO 8601 only).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reader {
    /// Grouped numbers in text read as numbers.
    pub grouping: bool,
    /// Text dates read in the locale's date order.
    pub local_dates: bool,
}

impl Default for Reader {
    fn default() -> Self {
        Reader {
            grouping: true,
            local_dates: false,
        }
    }
}

/// The candidates nearest `name`, matched case aside (at most five); every candidate (up to
/// 50) when none is near (0.1's `address.nearest`).
pub(crate) fn nearest(name: &str, candidates: &[&str]) -> Vec<String> {
    let mut folded: Vec<(String, &str)> = Vec::new();
    for candidate in candidates {
        let key = casefold(candidate);
        if !folded.iter().any(|(k, _)| *k == key) {
            folded.push((key, candidate));
        }
    }
    let keys: Vec<&str> = folded.iter().map(|(k, _)| k.as_str()).collect();
    let close = close_matches(&casefold(name), &keys, 5, 0.5);
    if close.is_empty() {
        return candidates.iter().take(50).map(|c| (*c).to_owned()).collect();
    }
    close
        .iter()
        .filter_map(|m| folded.iter().find(|(k, _)| k == m).map(|(_, c)| (*c).to_owned()))
        .collect()
}

/// Python's `str.isspace` for one character.
pub(crate) fn is_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// Python's `str.strip()`.
pub(crate) fn strip(text: &str) -> &str {
    text.trim_matches(is_space)
}

/// Python's `str.split()`.
pub(crate) fn words(text: &str) -> Vec<&str> {
    text.split(is_space).filter(|w| !w.is_empty()).collect()
}

/// Python's `len` of a text: its characters.
pub(crate) fn chars(text: &str) -> usize {
    text.chars().count()
}

/// A whole number as Python's `isinstance(value, int)` takes one (`bool` aside): a JSON
/// integer.
pub(crate) fn int(value: &Value) -> Option<i64> {
    match value {
        Value::Number(n) if n.is_i64() || n.is_u64() => Some(n.as_i64().unwrap_or(i64::MAX)),
        _ => None,
    }
}

/// A list as 0.1 takes one (a `Sequence` that is not text or a mapping): a JSON array.
pub(crate) fn list(value: &Value) -> Option<&Vec<Value>> {
    value.as_array()
}

/// A value as Python's `bool` reads it.
pub(crate) fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

//! Owns: values a caller judged, one per row, kept as a dataset traced to the cells judged
//! (xlsx-agent 0.1.43's `record.py`, `record_values`): what `xlsx_record_values` keeps as
//! `d:<id>`.
//!
//! **What is kept.** A row per recorded key, in the table's row order (not the order
//! given): the key column's value (its name and type as in the table), `column` (the value
//! as given, text; with `type: "number"` a number) and `note` (the caller's short reason,
//! blank when none). The dataset's key column is the first. Sources: the key's own cell for
//! the key, the source cell for the value and the note, written as a table's values are
//! (`ooxml_sheets::source`: by key where the table's key column names every row once, else
//! the cell's address). [`RecordedDetail`] says how it was recorded, which `add` must match.
//!
//! **Repeated keys.** A key is matched among the rows with text in `source` only: rows
//! without text that share it are left out (a note counts them). A key that two or more
//! rows with text hold names no one row: that value alone is not recorded (`refused`,
//! `key_shared`), the rest of the call is.
//!
//! **Numbers.** `type: "number"` takes JSON numbers and strings that are plain numbers as
//! code writes them (`3`, `2.5`, `-1e3`), kept as numbers.
//!
//! **Adding.** A dataset this engine made with the same table, key, source, column and type
//! is extended: a key it holds sent again with the same value is no error (its note replaced
//! when one is given), with another value refused (`already_recorded`); a key it holds that
//! no longer names one row with text refuses the call (`add_stale`).
//!
//! **Refused before anything is kept** ([`RecordError`], every problem of the call at once,
//! each by its place in `values`): a key no row has (`unknown_key`, with the rows whose key
//! is loosely equal), a key twice, a value from an empty source cell, an empty value, a
//! value not a number, a key recorded earlier with another value. Messages name places and
//! rows, never a key, a value or source text.
//!
//! Must not: change the workbook; name a value in a message.

use ooxml_base::pyfmt::{repr_float, repr_str};
use ooxml_base::pystr::{casefold, decimal_value, is_decimal};
use ooxml_sheets::address::{Column, Row};
use ooxml_sheets::cells::CellData;
use ooxml_sheets::source::{Region, SourceRows};
use ooxml_tools::datasets::{Cache, Dataset, DatasetError};
use ooxml_tools::keys::{loose_key, Run};
use ooxml_tools::sources::Cell;
use ooxml_tools::written::py_space;
use serde_json::{json, Map, Value};
use std::cell::OnceCell;
use std::collections::HashMap;

/// The name of the column holding each value's note.
pub(super) const NOTE: &str = "note";
/// The most problems a refusal names by kind; the rest are counted.
const NAMED: usize = 20;
/// The most rows suggested for one unknown key, and named for a key held by several.
const SUGGESTED: usize = 3;

/// How a dataset was recorded (0.1's `detail["recorded"]`): what `add` must match.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RecordedDetail {
    pub(crate) table: String,
    pub(crate) key: String,
    pub(crate) source: String,
    pub(crate) column: String,
    pub(crate) type_: &'static str,
}

impl RecordedDetail {
    fn fields(&self) -> [(&'static str, &str); 5] {
        [
            ("table", &self.table),
            ("key", &self.key),
            ("source", &self.source),
            ("column", &self.column),
            ("type", self.type_),
        ]
    }
}

/// A call refused before anything was kept (0.1's `RecordError`): `code` the first
/// problem's kind, `field` the argument at fault, every problem by its place in `values`,
/// and the rows to read.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct RecordError {
    pub(super) code: &'static str,
    pub(super) message: String,
    pub(super) field: &'static str,
    pub(super) problems: Vec<Map<String, Value>>,
    pub(super) valid_options: Vec<String>,
}

impl RecordError {
    fn new(code: &'static str, message: impl Into<String>, field: &'static str) -> RecordError {
        RecordError {
            code,
            message: message.into(),
            field,
            problems: Vec::new(),
            valid_options: Vec::new(),
        }
    }
}

/// One item of `values`, as given.
pub(super) struct Item<'a> {
    pub(super) key: Option<&'a Value>,
    pub(super) value: Option<&'a Value>,
    pub(super) note: Option<&'a Value>,
}

/// What the engine reads of the table: its address and columns, each row's key in the key
/// column, and the key and source columns as a source reads them.
pub(super) struct Table<'a> {
    pub(super) region: &'a Region,
    pub(super) key_name: String,
    pub(super) source_name: String,
    pub(super) keys: Vec<Option<String>>,
    pub(super) key_rows: SourceRows,
    pub(super) source_rows: SourceRows,
}

/// What [`record_values`] kept.
pub(super) struct Recorded {
    /// The dataset's columns: the key's, the values' and `note`.
    pub(super) columns: Vec<String>,
    /// A row per key recorded, in the table's row order.
    pub(super) rows: Vec<Vec<Cell>>,
    /// Each value's source cells.
    pub(super) sources: Vec<Vec<Vec<String>>>,
    /// The columns' type labels.
    pub(super) types: Vec<Option<String>>,
    /// The formula cells the key and source columns were read from, by cache status.
    pub(super) cache: Vec<(&'static str, i64)>,
    /// The rows with source text and no value: (key, source cell).
    pub(super) not_recorded: Vec<(String, String)>,
    /// The rows with source text and no key, by position.
    pub(super) no_key: Vec<String>,
    /// How many rows got each value (as `counts` keys it), in the order first met.
    pub(super) counts: Vec<(String, usize)>,
    /// What was read as meant.
    pub(super) notes: Vec<String>,
    /// The keys new to the dataset.
    pub(super) added: usize,
    /// The rows with text whose key another such row holds, by position.
    pub(super) shared: Vec<String>,
    /// The keys of `not_recorded` another row holds too.
    pub(super) repeated: Vec<String>,
    /// The values not recorded while the rest were (`key_shared`), in the order given.
    pub(super) refused: Vec<Map<String, Value>>,
}

impl Recorded {
    pub(super) fn recorded(&self) -> usize {
        self.rows.len()
    }

    /// The dataset kept: the key column first, its detail how it was recorded.
    ///
    /// # Errors
    /// A dataset the parts cannot make (not expected).
    pub(super) fn dataset(&self, made: RecordedDetail) -> Result<Dataset, DatasetError> {
        let counts: Vec<(&str, i64)> = self.cache.iter().map(|(s, n)| (*s, *n)).collect();
        Ok(Dataset::new(self.columns.clone(), self.rows.clone())?
            .with_sources(self.sources.clone())?
            .with_keys(1)?
            .with_types(self.types.clone())?
            .with_cache(Cache::new(&counts)?)
            .with_detail(std::sync::Arc::new(made)))
    }
}

/// A value recorded: text, or a number (a whole one's digits as Python writes them).
#[derive(Debug, Clone, PartialEq)]
enum Judged {
    Text(String),
    Int(String),
    Float(f64),
}

impl Judged {
    fn cell(&self) -> Cell {
        match self {
            Judged::Text(t) => Cell::Text(t.clone()),
            Judged::Int(d) => Cell::Int(d.clone()),
            Judged::Float(f) => Cell::Float(*f),
        }
    }

    fn of(cell: &Cell) -> Option<Judged> {
        match cell {
            Cell::Text(t) => Some(Judged::Text(t.clone())),
            Cell::Int(d) => Some(Judged::Int(d.clone())),
            Cell::Float(f) => Some(Judged::Float(*f)),
            _ => None,
        }
    }

    /// The value as Python's `==` and `hash` see it: a number by its value (3 and 3.0 one).
    fn identity(&self) -> String {
        match self {
            Judged::Text(t) => format!("t{t}"),
            Judged::Int(d) => format!("n{d}"),
            Judged::Float(f) => format!("n{}", count_key_float(*f)),
        }
    }

    /// As a `counts` key (0.1's `_key`): text as given, a whole number's digits.
    fn count_key(&self) -> String {
        match self {
            Judged::Text(t) => t.clone(),
            Judged::Int(d) => d.clone(),
            Judged::Float(f) => count_key_float(*f),
        }
    }
}

/// A float as `_key` writes it: a whole one's digits, else its repr.
fn count_key_float(value: f64) -> String {
    if value.is_finite() && value.fract() == 0.0 {
        let digits = format!("{value:.0}");
        if digits == "-0" {
            "0".to_owned()
        } else {
            digits
        }
    } else {
        repr_float(value)
    }
}

/// Python's `str.strip()` of white space.
fn strip(text: &str) -> &str {
    text.trim_matches(py_space)
}

/// A given key, value or note as text (0.1's `_text`): a whole number's digits; `None` for
/// nothing.
fn as_text(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::Null => None,
        Value::String(s) => Some(s.clone()),
        Value::Bool(b) => Some(if *b { "True" } else { "False" }.to_owned()),
        Value::Number(n) => Some(match n.as_f64() {
            Some(f) if n.is_f64() => count_key_float(f),
            _ => n.to_string(),
        }),
        other => Some(other.to_string()),
    }
}

/// Whether a given text is blank (0.1's `_blank`): none, or white space only.
fn blank(text: Option<&str>) -> bool {
    text.is_none_or(|t| strip(t).is_empty())
}

/// Whether a cell holds no text to judge.
fn blank_cell(value: &CellData) -> bool {
    match value {
        CellData::Blank => true,
        CellData::Text(t) => strip(t).is_empty(),
        _ => false,
    }
}

/// A whole number's digits as Python's `int()` writes them: no sign for 0 or `+`, no
/// leading zeros; its digits any Unicode decimal digits.
fn int_digits(negative: bool, digits: &str) -> String {
    let ascii: String = digits
        .chars()
        .filter_map(|c| decimal_value(c).and_then(|d| char::from_digit(d, 10)))
        .collect();
    let trimmed = ascii.trim_start_matches('0');
    match (trimmed.is_empty(), negative) {
        (true, _) => "0".to_owned(),
        (false, true) => format!("-{trimmed}"),
        (false, false) => trimmed.to_owned(),
    }
}

/// A plain number as code writes it (0.1's `_PLAIN_NUMBER`): `[+-]?(\d+(\.\d*)?|\.\d+)([eE][+-]?\d+)?`,
/// `\d` any Unicode decimal digit; whether it is whole (`[+-]?\d+`). `None`: not one.
fn plain_number(text: &str) -> Option<(bool, String)> {
    let chars: Vec<char> = text.chars().collect();
    let mut at = 0;
    let digits = |at: &mut usize| {
        let start = *at;
        while chars.get(*at).copied().is_some_and(is_decimal) {
            *at += 1;
        }
        *at - start
    };
    if matches!(chars.first(), Some('+' | '-')) {
        at += 1;
    }
    let whole = digits(&mut at);
    let mut fraction = 0;
    let mut point = false;
    if chars.get(at) == Some(&'.') {
        point = true;
        at += 1;
        fraction = digits(&mut at);
    }
    if whole == 0 && fraction == 0 {
        return None;
    }
    let mut exponent = false;
    if matches!(chars.get(at), Some('e' | 'E')) {
        exponent = true;
        at += 1;
        if matches!(chars.get(at), Some('+' | '-')) {
            at += 1;
        }
        if digits(&mut at) == 0 {
            return None;
        }
    }
    if at != chars.len() {
        return None;
    }
    let ascii: String = chars
        .iter()
        .map(|c| decimal_value(*c).and_then(|d| char::from_digit(d, 10)).unwrap_or(*c))
        .collect();
    Some((!point && !exponent, ascii))
}

/// A value given for `type: "number"` as a number (0.1's `_number`): a JSON number, or a
/// string that is a plain number; `None` for anything else, or one not finite.
fn as_number(value: &Value) -> Option<Judged> {
    match value {
        Value::Number(n) if n.is_f64() => n.as_f64().filter(|f| f.is_finite()).map(Judged::Float),
        Value::Number(n) => Some(Judged::Int(n.to_string())),
        Value::String(s) => {
            let text = strip(s);
            let (whole, ascii) = plain_number(text)?;
            if whole {
                let negative = ascii.starts_with('-');
                Some(Judged::Int(int_digits(negative, ascii.trim_start_matches(['+', '-']))))
            } else {
                ascii.parse::<f64>().ok().filter(|f| f.is_finite()).map(Judged::Float)
            }
        }
        _ => None,
    }
}

fn problem(code: &str, item: usize) -> Map<String, Value> {
    let mut p = Map::new();
    p.insert("code".into(), Value::from(code));
    p.insert("item".into(), Value::from(item));
    p
}

fn with(mut p: Map<String, Value>, key: &str, value: Value) -> Map<String, Value> {
    p.insert(key.into(), value);
    p
}

fn position_row(p: usize) -> Row {
    Row::Position(u32::try_from(p).unwrap_or(u32::MAX))
}

/// A cell's value as a dataset holds it (0.1's `table_dataset`).
fn data_cell(value: &CellData) -> Cell {
    match value {
        CellData::Blank => Cell::Blank,
        CellData::Integer(n) => Cell::Int(n.to_string()),
        CellData::Float(f) => Cell::Float(*f),
        CellData::Text(text) => Cell::Text(text.clone()),
        CellData::Bool(b) => Cell::Bool(*b),
    }
}

/// The output column checked (0.1's `bad_column`).
///
/// # Errors
/// A column blank, or the key column's name or `note`.
pub(super) fn check_column(column: &str, key_name: &str) -> Result<(), RecordError> {
    if strip(column).is_empty() {
        return Err(RecordError::new(
            "bad_column",
            "column names the output column (outcome)",
            "column",
        ));
    }
    let folded = casefold(column);
    if folded == casefold(key_name) || folded == NOTE {
        return Err(RecordError::new(
            "bad_column",
            format!(
                "column {} is taken in the dataset: its columns are the key ({}), yours and {}; name it otherwise",
                repr_str(column),
                repr_str(key_name),
                repr_str(NOTE)
            ),
            "column",
        ));
    }
    Ok(())
}

/// The earlier dataset's rows by key, when it was recorded as this call records (0.1's
/// `add_to` check).
///
/// # Errors
/// `add_mismatch`: another kind of dataset, or recorded otherwise.
pub(super) fn earlier_rows(
    add_to: &Dataset,
    made: &RecordedDetail,
) -> Result<Vec<(String, Option<Earlier>)>, RecordError> {
    let detail = add_to.detail().and_then(|d| d.downcast_ref::<RecordedDetail>());
    let Some(detail) = detail else {
        return Err(RecordError::new(
            "add_mismatch",
            "add extends a dataset kept by recording values; this id holds another kind: choose another id, or leave add out to replace it",
            "add",
        ));
    };
    if detail != made {
        let differ: Vec<String> = detail
            .fields()
            .iter()
            .zip(made.fields())
            .filter(|((_, was), (_, now))| was != now)
            .map(|((name, was), (_, now))| format!("{name} {} (this call {})", repr_str(was), repr_str(now)))
            .collect();
        return Err(RecordError::new(
            "add_mismatch",
            format!(
                "add extends a dataset recorded with the same table, key, source, column and type; it was recorded with {}: send those, choose another id, or leave add out to replace it",
                differ.join(", ")
            ),
            "add",
        ));
    }
    Ok(add_to
        .rows()
        .iter()
        .map(|row| {
            let key = match row.first() {
                Some(Cell::Text(t)) => t.clone(),
                Some(Cell::Int(d)) => d.clone(),
                Some(Cell::Float(f)) => count_key_float(*f),
                Some(Cell::Bool(b)) => if *b { "True" } else { "False" }.to_owned(),
                _ => String::new(),
            };
            let value = row.get(1).and_then(Judged::of);
            let note = match row.get(2) {
                Some(Cell::Text(t)) => Some(t.clone()),
                _ => None,
            };
            (key, value.map(|v| Earlier { value: v, note }))
        })
        .collect())
}

/// A row an earlier call recorded: its value and note.
#[derive(Debug, Clone)]
pub(super) struct Earlier {
    value: Judged,
    note: Option<String>,
}

/// A table's rows by key: which have text to judge, the rows of each key with text (in the
/// order first met) and of every key, and, when first asked for, the keys' loose forms.
struct Index<'t> {
    table: &'t Table<'t>,
    has_text: Vec<bool>,
    with_text: Vec<(&'t str, Vec<usize>)>,
    with_text_at: HashMap<&'t str, usize>,
    every: HashMap<&'t str, Vec<usize>>,
    loose: OnceCell<HashMap<Vec<Run>, Vec<usize>>>,
}

impl<'t> Index<'t> {
    fn new(table: &'t Table<'t>) -> Index<'t> {
        let has_text: Vec<bool> = table
            .source_rows
            .rows
            .iter()
            .map(|row| row.first().is_some_and(|v| !blank_cell(&v.v)))
            .collect();
        let mut index = Index {
            table,
            has_text,
            with_text: Vec::new(),
            with_text_at: HashMap::new(),
            every: HashMap::new(),
            loose: OnceCell::new(),
        };
        for (i, k) in table.keys.iter().enumerate() {
            let Some(k) = k.as_deref() else { continue };
            let position = i + 1;
            index.every.entry(k).or_default().push(position);
            if index.text_at(position) {
                match index.with_text_at.get(k).and_then(|at| index.with_text.get_mut(*at)) {
                    Some((_, rows)) => rows.push(position),
                    None => {
                        index.with_text_at.insert(k, index.with_text.len());
                        index.with_text.push((k, vec![position]));
                    }
                }
            }
        }
        index
    }

    /// Whether row `position` (from 1) has text to judge.
    fn text_at(&self, position: usize) -> bool {
        self.has_text.get(position.wrapping_sub(1)).copied().unwrap_or(false)
    }

    /// The rows with text holding key `k`.
    fn found(&self, k: &str) -> &[usize] {
        self.with_text_at
            .get(k)
            .and_then(|at| self.with_text.get(*at))
            .map_or(&[], |(_, rows)| rows.as_slice())
    }

    /// The key of row `position`.
    fn key(&self, position: usize) -> Option<&'t str> {
        self.table.keys.get(position.wrapping_sub(1)).and_then(Option::as_deref)
    }

    /// Column `name` of row `position`, as an address (`t:Shelf/#4/Ref`).
    fn row(&self, position: usize, name: &str) -> String {
        self.table
            .region
            .at(Some(position_row(position)), Some(Column::Name(name.to_owned())))
    }

    /// Row `position`, as an address (`t:Shelf/#4`).
    fn whole_row(&self, position: usize) -> String {
        self.table.region.at(Some(position_row(position)), None)
    }

    /// Why key `wanted` (item `n`) names no row with text: a row holds it with an empty
    /// source cell (`empty_source`), or none does (`unknown_key`, with the rows whose key is
    /// loosely equal: rows with text, and rows of keys no row with text holds).
    fn unknown(&self, n: usize, wanted: Option<&str>) -> Map<String, Value> {
        if let Some(first) = wanted.and_then(|w| self.every.get(w)).and_then(|ps| ps.first()) {
            return with(
                problem("empty_source", n),
                "row",
                Value::from(self.row(*first, &self.table.source_name)),
            );
        }
        let loose = self.loose.get_or_init(|| {
            let mut out: HashMap<Vec<Run>, Vec<usize>> = HashMap::new();
            for (i, k) in self.table.keys.iter().enumerate() {
                let Some(k) = k.as_deref() else { continue };
                if self.text_at(i + 1) || !self.with_text_at.contains_key(k) {
                    out.entry(loose_key(k)).or_default().push(i + 1);
                }
            }
            out
        });
        let like: &[usize] = match wanted {
            Some(w) if !w.is_empty() => loose.get(&loose_key(w)).map_or(&[], Vec::as_slice),
            _ => &[],
        };
        let mut seen: Vec<&str> = Vec::new();
        let mut near: Vec<Value> = Vec::new();
        for p in like {
            if let Some(k) = self.key(*p) {
                if !seen.contains(&k) && near.len() < SUGGESTED {
                    seen.push(k);
                    near.push(json!({"row": self.row(*p, &self.table.key_name), "key": k}));
                }
            }
        }
        with(problem("unknown_key", n), "like", Value::Array(near))
    }
}

/// The values of a call judged one by one: the problems met, the values refused alone (a
/// shared key), each row's value and note, the item that named each row, and how many rows
/// without text share a recorded key.
#[derive(Default)]
struct Judging {
    problems: Vec<Map<String, Value>>,
    shared: Vec<Map<String, Value>>,
    given: HashMap<usize, (Judged, Option<String>)>,
    item_of: HashMap<usize, usize>,
    ignored: usize,
}

impl Judging {
    /// Item `n`, judged against `index` (`number`: numbers only; `earlier`: the values an
    /// earlier call recorded, by key).
    fn item(
        &mut self,
        index: &Index<'_>,
        (n, item): (usize, &Item<'_>),
        number: bool,
        earlier: &HashMap<&str, &Earlier>,
    ) {
        let wanted = as_text(item.key);
        let found = wanted.as_deref().map_or(&[][..], |w| index.found(w));
        let key_name = index.table.key_name.as_str();
        if found.len() > 1 {
            let rows: Vec<Value> = found
                .iter()
                .take(SUGGESTED)
                .map(|p| Value::from(index.row(*p, key_name)))
                .collect();
            let p = with(problem("key_shared", n), "key", Value::from(wanted.unwrap_or_default()));
            self.shared.push(with(p, "rows", Value::Array(rows)));
            return;
        }
        let Some(&position) = found.first() else {
            self.problems.push(index.unknown(n, wanted.as_deref()));
            return;
        };
        let wanted = wanted.unwrap_or_default();
        let at_row = |code: &str| with(problem(code, n), "row", Value::from(index.row(position, key_name)));
        if let Some(first) = self.item_of.get(&position) {
            self.problems
                .push(with(at_row("key_twice"), "first", Value::from(*first)));
            return;
        }
        self.item_of.insert(position, n);
        self.ignored += index
            .every
            .get(wanted.as_str())
            .map_or(0, |ps| ps.iter().filter(|p| **p != position).count());
        let value = match judged(item.value, number) {
            Ok(value) => value,
            Err(code) => {
                self.problems.push(at_row(code));
                return;
            }
        };
        if earlier
            .get(wanted.as_str())
            .is_some_and(|e| e.value.identity() != value.identity())
        {
            let p = with(problem("already_recorded", n), "key", Value::from(wanted.as_str()));
            self.problems
                .push(with(p, "row", Value::from(index.row(position, key_name))));
            return;
        }
        let note = as_text(item.note).filter(|t| !blank(Some(t)));
        self.given.insert(position, (value, note));
    }

    /// The rows an earlier call recorded added to this call's (`added` the keys new to the
    /// dataset).
    ///
    /// # Errors
    /// `add_stale`: a key recorded earlier no longer names one row with text.
    fn add(&mut self, index: &Index<'_>, earlier: &[(String, Earlier)]) -> Result<usize, RecordError> {
        let mut added = self.given.len();
        let mut lost = 0;
        for (k, before) in earlier {
            match index.found(k) {
                [one] => match self.given.get_mut(one) {
                    Some(now) => {
                        added -= 1;
                        if now.1.is_none() {
                            now.1.clone_from(&before.note);
                        }
                    }
                    None => {
                        self.given.insert(*one, (before.value.clone(), before.note.clone()));
                    }
                },
                _ => lost += 1,
            }
        }
        if lost > 0 {
            return Err(RecordError::new(
                "add_stale",
                format!(
                    "{lost} key(s) recorded earlier no longer name one row of {} with text in {} (the workbook changed): record every value again without add",
                    index.table.region.whole_text(),
                    repr_str(&index.table.source_name)
                ),
                "add",
            ));
        }
        Ok(added)
    }
}

/// A value given as recorded (`number`: numbers only); the problem's code where it cannot
/// be: `empty_value` (blank), `not_number`.
fn judged(value: Option<&Value>, number: bool) -> Result<Judged, &'static str> {
    if number {
        let blank_given = match value {
            None | Some(Value::Null) => true,
            Some(Value::String(s)) => strip(s).is_empty(),
            _ => false,
        };
        if blank_given {
            return Err("empty_value");
        }
        return value.and_then(as_number).ok_or("not_number");
    }
    match as_text(value) {
        Some(t) if !blank(Some(&t)) => Ok(Judged::Text(t)),
        _ => Err("empty_value"),
    }
}

/// Keeps `values`, judged from `table`'s `source` column of the rows named by key, as a
/// dataset (see the module's notes); `number` takes numbers only; `earlier` the rows of the
/// dataset added to; `notes` what was read as meant so far.
///
/// # Errors
/// A call refused ([`RecordError`]).
pub(super) fn record_values(
    table: &Table<'_>,
    (column, number): (&str, bool),
    values: &[Item<'_>],
    earlier: Option<Vec<(String, Option<Earlier>)>>,
    notes: Vec<String>,
) -> Result<Recorded, RecordError> {
    let index = Index::new(table);
    let earlier: Vec<(String, Earlier)> = earlier
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(k, v)| v.map(|v| (k, v)))
        .collect();
    let earlier_of: HashMap<&str, &Earlier> = earlier.iter().map(|(k, v)| (k.as_str(), v)).collect();
    let mut judging = Judging::default();
    for item in values.iter().enumerate() {
        judging.item(&index, item, number, &earlier_of);
    }
    if !judging.problems.is_empty() || (!judging.shared.is_empty() && judging.given.is_empty()) {
        let mut everything: Vec<Map<String, Value>> = std::mem::take(&mut judging.problems)
            .into_iter()
            .chain(judging.shared)
            .collect();
        everything.sort_by_key(|p| p.get("item").and_then(Value::as_u64).unwrap_or(0));
        return Err(refusal(
            everything,
            &table.region.whole_text(),
            &table.key_name,
            &table.source_name,
        ));
    }
    let added = judging.add(&index, &earlier)?;
    Ok(kept(&index, judging, (column, number), (notes, added)))
}

/// What is kept and listed once every value was judged.
fn kept(
    index: &Index<'_>,
    judging: Judging,
    (column, number): (&str, bool),
    (notes, added): (Vec<String>, usize),
) -> Recorded {
    let table = index.table;
    let mut notes = notes;
    let mut rows: Vec<Vec<Cell>> = Vec::new();
    let mut sources: Vec<Vec<Vec<String>>> = Vec::new();
    let mut not_recorded: Vec<(String, String)> = Vec::new();
    let mut no_key: Vec<String> = Vec::new();
    let mut counts = Counts::default();
    for position in 1..=table.keys.len() {
        let i = position - 1;
        let cell = table.source_rows.sources.get(i).and_then(|r| r.first()).cloned();
        if let Some((value, note)) = judging.given.get(&position) {
            let key = table
                .key_rows
                .rows
                .get(i)
                .and_then(|r| r.first())
                .map_or(Cell::Blank, |v| data_cell(&v.v));
            let key_source = table.key_rows.sources.get(i).and_then(|r| r.first()).cloned();
            rows.push(vec![key, value.cell(), note.clone().map_or(Cell::Blank, Cell::Text)]);
            let cell: Vec<String> = cell.into_iter().collect();
            sources.push(vec![key_source.into_iter().collect(), cell.clone(), cell]);
            counts.add(value);
        } else if index.text_at(position) {
            match index.key(position) {
                None => no_key.push(index.whole_row(position)),
                Some(k) => not_recorded.push((
                    k.to_owned(),
                    cell.unwrap_or_else(|| index.row(position, &table.source_name)),
                )),
            }
        }
    }
    if judging.ignored > 0 {
        notes.push(format!(
            "{} row(s) without text in {} share a key with a row recorded: left out (keys are matched among rows with text)",
            judging.ignored, table.source_name
        ));
    }
    let key_type = table.key_rows.types.first().copied().flatten().map(str::to_owned);
    let kind = if number { "number" } else { "text" };
    let shared = index
        .with_text
        .iter()
        .filter(|(_, ps)| ps.len() > 1)
        .flat_map(|(_, ps)| ps.iter().map(|p| index.whole_row(*p)))
        .collect();
    let mut repeated: Vec<String> = Vec::new();
    for (k, _) in &not_recorded {
        if index.every.get(k.as_str()).is_some_and(|ps| ps.len() > 1) && !repeated.contains(k) {
            repeated.push(k.clone());
        }
    }
    Recorded {
        columns: vec![table.key_name.clone(), column.to_owned(), NOTE.to_owned()],
        rows,
        sources,
        types: vec![key_type, Some(kind.to_owned()), Some("text".to_owned())],
        cache: cache_of(&[&table.key_rows, &table.source_rows]),
        not_recorded,
        no_key,
        counts: counts.0,
        notes,
        added,
        shared,
        repeated,
        refused: judging.shared,
    }
}

/// How many rows got each value, in the order first met, a number by its value (3 and 3.0
/// one, as Python's dict keys are).
#[derive(Default)]
struct Counts(Vec<(String, usize)>, HashMap<String, usize>);

impl Counts {
    fn add(&mut self, value: &Judged) {
        let identity = value.identity();
        match self.1.get(&identity).and_then(|at| self.0.get_mut(*at)) {
            Some((_, n)) => *n += 1,
            None => {
                self.1.insert(identity, self.0.len());
                self.0.push((value.count_key(), 1));
            }
        }
    }
}

/// The formula cells `read` were read from, by cache status, in the order first met.
fn cache_of(read: &[&SourceRows]) -> Vec<(&'static str, i64)> {
    let mut cache: Vec<(&'static str, i64)> = Vec::new();
    for source in read {
        for (status, n) in &source.cache {
            let n = i64::try_from(*n).unwrap_or(i64::MAX);
            match cache.iter_mut().find(|(s, _)| s == status) {
                Some((_, c)) => *c += n,
                None => cache.push((status, n)),
            }
        }
    }
    cache
}

/// What each kind of problem is called in a refusal's message.
fn said(code: &str) -> &'static str {
    match code {
        "unknown_key" => "unknown key",
        "key_twice" => "key given twice",
        "key_shared" => "key held by two or more rows with text to judge",
        "not_number" => "not a number (type number)",
        "already_recorded" => "key recorded earlier with another value",
        "empty_source" => "source cell empty (nothing there was judged)",
        "empty_value" => "empty value (leave the key out to record nothing for it)",
        _ => "not an object {key, value, note}",
    }
}

/// The way out for a key two or more rows with text hold (rule 2); `place` the list whose
/// `rows` name them (0.1's `shared_way`).
pub(super) fn shared_way(place: &str, source: &str) -> String {
    format!(
        "{place} rows are the rows holding the key with text in {}: give each its own key in the workbook, or leave the key out",
        repr_str(source)
    )
}

/// One refusal naming every problem by kind and place (rule 2), the way out each (0.1's
/// `_refusal`).
fn refusal(problems: Vec<Map<String, Value>>, table: &str, key: &str, source: &str) -> RecordError {
    let code_of = |p: &Map<String, Value>| p.get("code").and_then(Value::as_str).unwrap_or_default().to_owned();
    let mut kinds: Vec<(String, Vec<u64>)> = Vec::new();
    for p in &problems {
        let code = code_of(p);
        let item = p.get("item").and_then(Value::as_u64).unwrap_or(0);
        match kinds.iter_mut().find(|(c, _)| *c == code) {
            Some((_, items)) => items.push(item),
            None => kinds.push((code, vec![item])),
        }
    }
    let parts: Vec<String> = kinds
        .iter()
        .map(|(code, items)| {
            let shown: Vec<String> = items.iter().take(NAMED).map(|i| format!("values[{i}]")).collect();
            let more = if items.len() > NAMED {
                format!(" and {} more", items.len() - NAMED)
            } else {
                String::new()
            };
            format!("{} ({}): {}{more}", said(code), items.len(), shown.join(", "))
        })
        .collect();
    let has = |code: &str| kinds.iter().any(|(c, _)| c == code);
    let mut ways: Vec<String> = Vec::new();
    if has("unknown_key") {
        ways.push(format!("keys are matched exactly as column {} holds them; problems' like gives the rows whose key is loosely equal (case, spaces, separators, leading zeros) and that key as held: send it so", repr_str(key)));
    }
    if has("empty_source") {
        ways.push(format!("leave out the keys whose {} is empty", repr_str(source)));
    }
    if has("key_shared") {
        ways.push(shared_way("problems'", source));
    }
    if has("not_number") {
        ways.push("type number takes numbers: 3, 2.5, or text written so (\"2.5\")".to_owned());
    }
    if has("already_recorded") {
        ways.push(
            "with add, a key recorded earlier keeps its value: leave it out, or record every value again without add"
                .to_owned(),
        );
    }
    let options: Vec<String> = problems
        .iter()
        .filter_map(|p| p.get("like").and_then(Value::as_array))
        .flatten()
        .filter_map(|r| r.get("row").and_then(Value::as_str).map(str::to_owned))
        .take(50)
        .collect();
    let mut message = format!("nothing was recorded from {table}: {}", parts.join("; "));
    if !ways.is_empty() {
        message.push_str(". ");
        message.push_str(&ways.join("; "));
    }
    let code = match problems.first().map(code_of).as_deref() {
        Some("unknown_key") => "unknown_key",
        Some("key_twice") => "key_twice",
        Some("key_shared") => "key_shared",
        Some("not_number") => "not_number",
        Some("already_recorded") => "already_recorded",
        Some("empty_source") => "empty_source",
        Some("empty_value") => "empty_value",
        _ => "bad_item",
    };
    RecordError {
        code,
        message,
        field: "values",
        problems: problems.into_iter().take(NAMED * 2).collect(),
        valid_options: options,
    }
}

#[cfg(test)]
mod tests {
    use super::{as_number, as_text, count_key_float, Judged};
    use serde_json::json;

    #[test]
    fn numbers_are_read_as_python_reads_them() {
        assert_eq!(as_number(&json!("+007")), Some(Judged::Int("7".into())));
        assert_eq!(as_number(&json!("-0")), Some(Judged::Int("0".into())));
        assert_eq!(as_number(&json!(" 2.5 ")), Some(Judged::Float(2.5)));
        assert_eq!(as_number(&json!("2.")), Some(Judged::Float(2.0)));
        assert_eq!(as_number(&json!(".5e1")), Some(Judged::Float(5.0)));
        assert_eq!(as_number(&json!("-1e3")), Some(Judged::Float(-1000.0)));
        assert_eq!(as_number(&json!("١٢")), Some(Judged::Int("12".into())));
        assert_eq!(as_number(&json!("1e400")), None);
        assert_eq!(as_number(&json!("1,5")), None);
        assert_eq!(as_number(&json!("e3")), None);
        assert_eq!(as_number(&json!(".")), None);
        assert_eq!(as_number(&json!(3)), Some(Judged::Int("3".into())));
        assert_eq!(as_number(&json!(3.0)), Some(Judged::Float(3.0)));
    }

    #[test]
    fn values_as_text_and_counts_keys_are_python_s() {
        assert_eq!(as_text(Some(&json!(4.0))).as_deref(), Some("4"));
        assert_eq!(as_text(Some(&json!(2.5))).as_deref(), Some("2.5"));
        assert_eq!(as_text(Some(&json!(4))).as_deref(), Some("4"));
        assert_eq!(count_key_float(1e20), "100000000000000000000");
        assert_eq!(count_key_float(-0.0), "0");
        assert_eq!(count_key_float(1e301).len(), 302);
        assert_eq!(count_key_float(0.1), "0.1");
        assert_eq!(Judged::Int("3".into()).identity(), Judged::Float(3.0).identity());
    }
}

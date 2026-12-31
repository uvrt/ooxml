//! Owns: a derive's two passes over its rows (xlsx-agent 0.1.43's `derive._type_pass`,
//! `_coerced_type`, `_second_pass`, `_use`, `_shown`, `_reason`, `_group_key`, `_Acc`,
//! `_Cell`, `_Group` and `_State`): the first counts each read column's types (its type the
//! majority's, a text cell the caller coerces counted as what it reads as) and the text cells
//! that read as another type, so every refusal comes before anything is computed; the second
//! filters the rows, groups them by their cells (by type and value; a coerced cell by what it
//! reads as), and keeps per group, and per pivot value within it, what each measure needs -- an exact sum as partials,
//! extremes, ends, the numbers of a median, the keys of a distinct count, the rows as runs --
//! with every cell left out counted by reason, and every cell coerced counted.
//!
//! Must not: shape a result or name a cell's value in an error.

use super::super::query::filter::{iso_key, key, Key, LOOSENED};
use super::super::query::watch::Watch;
use super::super::query::{Count, Seen, FIRST, TYPES};
use super::bins::Bins;
use super::pivot::{Pivot, PivotKey, PivotValue, MAX_PIVOT_VALUES};
use super::plan::{fold, ordered, DeriveError, Keeps, Plan, Stop, MOMENTS, NUMBERS};
use super::sources::Runs;
use ooxml_sheets::book::FormatKind;
use ooxml_sheets::cells::{looks_like_date, serial_text, text_date, text_number, ReadSettings};
use ooxml_sheets::exact::Partials;
use ooxml_sheets::exact::Ratio;
use ooxml_tools::ToolError;
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};

/// The most groups (output rows before `top`).
pub(super) const MAX_GROUPS: usize = 10_000;
/// The most runs of source rows held, over every value.
const MAX_RUNS: usize = 1_000_000;
/// The most numbers (medians) and keys (distinct counts) held, over every value.
const MAX_KEPT: usize = 1_000_000;
/// The issue of a dataset's text that is one number or another, or none, by a locale that is
/// not known ([`ooxml_sheets::cells::reads_by_locale`]): never coerced.
pub(super) const LOCALE_NUMBER: &str = "locale_number_text";
const MS_PER_DAY: i64 = 86_400_000;

/// One cell as a pass reads it: what a read gives of it (`a`, `v`, `t`, `issue`, `serial`,
/// `cache`, `hidden`...), its row (the table's own), and whether a declared rule changed it
/// or found no value.
#[derive(Debug, Clone)]
pub(super) struct Read {
    pub(super) json: Map<String, Value>,
    pub(super) row: u32,
    pub(super) cleaned: bool,
    pub(super) unmatched: bool,
    /// Under whose settings its text is read as a number.
    pub(super) number: Numeral,
}

/// Under whose settings a text value is read as a number, and the number it reads as.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Numeral {
    /// Those the pass reads by: a workbook's cell.
    Pass,
    /// Its dataset's own, whatever workbook the call names.
    Own(Option<f64>),
    /// Its dataset's, which are not known: a number no locale reads as another.
    Unknown(Option<f64>),
}

impl Read {
    pub(super) fn seen(&self) -> Seen<'_> {
        Seen::of(&self.json)
    }

    pub(super) fn t(&self) -> &str {
        self.json.get("t").and_then(Value::as_str).unwrap_or("blank")
    }

    pub(super) fn v(&self) -> &Value {
        self.json.get("v").unwrap_or(&Value::Null)
    }

    pub(super) fn a(&self) -> &str {
        self.json.get("a").and_then(Value::as_str).unwrap_or_default()
    }

    pub(super) fn issue(&self) -> Option<&str> {
        self.json.get("issue").and_then(Value::as_str)
    }

    pub(super) fn flag(&self, name: &str) -> bool {
        self.json.get(name).and_then(Value::as_bool).unwrap_or(false)
    }
}

/// The rows a derive reads.
pub(super) trait Rows {
    /// How many rows there are.
    fn count(&self) -> usize;
    /// The value at row `position` (from 1) and column `offset` (from 0).
    ///
    /// # Errors
    /// A part that cannot be read.
    fn value(&self, position: usize, offset: usize) -> Result<Read, ToolError>;
}

/// What text a pass reads as numbers or dates (0.1's `coerce` with the workbook's locale):
/// the kinds the caller opts in to (`number_as_text`, `date_as_text`), how numbers are read,
/// and how dates are (in the locale's day order too).
pub(super) struct Coercing<'p> {
    pub(super) kinds: &'p [&'static str],
    numbers: &'p ReadSettings,
    dates: ReadSettings,
}

impl<'p> Coercing<'p> {
    /// The kinds `kinds`, text read under `settings`.
    pub(super) fn new(kinds: &'p [&'static str], settings: &'p ReadSettings) -> Coercing<'p> {
        Coercing {
            kinds,
            numbers: settings,
            dates: ReadSettings {
                local_dates: true,
                ..settings.clone()
            },
        }
    }

    /// Whether `value` is text of a kind the caller opts in to reading.
    fn opted(&self, value: &Read) -> bool {
        value.issue().is_some_and(|i| self.kinds.contains(&i))
    }

    /// The type a text cell with `issue` reads as, coerced (0.1's `_coerced_type`): `text`
    /// when it does not.
    fn coerced_type(&self, value: &Read, issue: &str) -> &'static str {
        if issue == "number_as_text" {
            return "number";
        }
        match value.v().as_str().and_then(|text| text_date(text, &self.dates)) {
            Some(shown) if shown.contains('T') => "datetime",
            Some(_) => "date",
            None => "text",
        }
    }
}

/// A count with its first addresses.
pub(super) fn counted(count: &mut Count, a: &str) {
    count.count += 1;
    if count.first.len() < FIRST {
        count.first.push(a.to_owned());
    }
}

fn new_count() -> Count {
    Count {
        count: 0,
        first: Vec::new(),
    }
}

/// `entries`' entry for `key`, made empty where there is none, in the order first met.
fn entry<'e, K: PartialEq + Clone, V>(entries: &'e mut Vec<(K, V)>, key: &K, make: impl FnOnce() -> V) -> &'e mut V {
    let at = match entries.iter().position(|(k, _)| k == key) {
        Some(at) => at,
        None => {
            entries.push((key.clone(), make()));
            entries.len() - 1
        }
    };
    // (the entry exists: found or just pushed)
    #[allow(clippy::indexing_slicing)]
    &mut entries[at].1
}

/// Each typed column's type, the majority's (0.1's `majority_type`), and per column its text
/// cells that read as another type, by issue (0.1's `_type_pass`): `local_date_text` for a
/// date in the locale's day order that the workbook was opened not to read, where `local` is
/// the reading that would (`None`: no such reading). A cell the caller coerces counts as
/// the type it reads as.
///
/// # Errors
/// A part that cannot be read.
#[allow(clippy::type_complexity)]
pub(super) fn type_pass(
    rows: &dyn Rows,
    offsets: &[usize],
    local: Option<&ReadSettings>,
    coercing: &Coercing<'_>,
) -> Result<(Vec<(usize, &'static str)>, Vec<(usize, Vec<(&'static str, Count)>)>), ToolError> {
    let mut counts: Vec<[usize; 10]> = vec![[0; 10]; offsets.len()];
    let mut issues: Vec<Vec<(&'static str, Count)>> = vec![Vec::new(); offsets.len()];
    if !offsets.is_empty() {
        for position in 1..=rows.count() {
            for (i, offset) in offsets.iter().enumerate() {
                let value = rows.value(position, *offset)?;
                let mut t = value.t();
                if t == "blank" {
                    continue;
                }
                if t == "text" {
                    let issue: Option<&'static str> = match value.issue() {
                        Some("number_as_text") => Some("number_as_text"),
                        Some("date_as_text") => Some("date_as_text"),
                        Some(LOCALE_NUMBER) => Some(LOCALE_NUMBER),
                        Some(_) => None,
                        None => local
                            .zip(value.v().as_str())
                            .is_some_and(|(settings, text)| looks_like_date(text, settings))
                            .then_some("local_date_text"),
                    };
                    if let (Some(issue), Some(found)) = (issue, issues.get_mut(i)) {
                        counted(entry(found, &issue, new_count), value.a());
                    }
                    if let Some(issue) = issue.filter(|i| coercing.kinds.contains(i)) {
                        t = coercing.coerced_type(&value, issue);
                    }
                }
                if let (Some(tally), Some(at)) = (counts.get_mut(i), TYPES.iter().position(|x| *x == t)) {
                    if let Some(n) = tally.get_mut(at) {
                        *n += 1;
                    }
                }
            }
        }
    }
    let types = offsets
        .iter()
        .zip(&counts)
        .map(|(o, tally)| (*o, majority(tally)))
        .collect();
    Ok((types, offsets.iter().copied().zip(issues).collect()))
}

/// The type most values have, a tie going to the type listed first; `blank` for none.
fn majority(tally: &[usize; 10]) -> &'static str {
    let mut best: Option<(usize, usize)> = None;
    for (at, n) in tally.iter().enumerate() {
        if *n == 0 || TYPES.get(at) == Some(&"blank") {
            continue;
        }
        if best.is_none_or(|(_, m)| *n > m) {
            best = Some((at, *n));
        }
    }
    best.and_then(|(at, _)| TYPES.get(at).copied()).unwrap_or("blank")
}

/// A group's key part: a cell by its type and value (a moment by its key).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) enum Part {
    Blank,
    Number(u64),
    Moment(Option<i64>),
    Text(String),
    Bool(bool),
    Other(String),
    /// The bin a row lies in (from 0).
    Bin(usize),
}

/// A group's key: its parts, by type.
pub(super) type GroupKey = Vec<(&'static str, Part)>;

/// A number's bits, 0 and -0 alike (as Python's equality takes them).
pub(super) fn number_bits(x: f64) -> u64 {
    if x == 0.0 {
        0
    } else {
        x.to_bits()
    }
}

/// What a cell counts as in a column of type `t` (0.1's `_use`).
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Used {
    Number(f64),
    Moment(i64),
    Value(Value),
}

impl Used {
    /// As a double (a moment's key as one).
    pub(super) fn float(&self) -> f64 {
        match self {
            Used::Number(x) => *x,
            #[allow(clippy::cast_precision_loss)] // a moment's key is well under 2^53
            Used::Moment(m) => *m as f64,
            Used::Value(v) => v.as_f64().unwrap_or(0.0),
        }
    }

    fn less(&self, other: &Used) -> bool {
        match (self, other) {
            (Used::Moment(a), Used::Moment(b)) => a < b,
            _ => self.float() < other.float(),
        }
    }
}

/// A sort key, as Python orders the values a derive sorts by.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum SortKey {
    Number(f64),
    Text(String, String),
    Bool(bool),
    /// A key column's value: its type's place first.
    Typed(usize, Option<Box<SortKey>>),
    /// A list's items, each by its folded text, then as written.
    Items(Vec<(String, String)>),
}

impl SortKey {
    pub(super) fn compare(&self, other: &SortKey) -> std::cmp::Ordering {
        use std::cmp::Ordering;
        match (self, other) {
            (SortKey::Number(a), SortKey::Number(b)) => a.partial_cmp(b).unwrap_or(Ordering::Equal),
            (SortKey::Text(f, t), SortKey::Text(g, u)) => f.cmp(g).then_with(|| t.cmp(u)),
            (SortKey::Bool(a), SortKey::Bool(b)) => a.cmp(b),
            (SortKey::Items(a), SortKey::Items(b)) => a.cmp(b),
            (SortKey::Typed(i, a), SortKey::Typed(j, b)) => i.cmp(j).then_with(|| match (a, b) {
                (Some(a), Some(b)) => a.compare(b),
                (None, Some(_)) => Ordering::Less,
                (Some(_), None) => Ordering::Greater,
                (None, None) => Ordering::Equal,
            }),
            _ => Ordering::Equal,
        }
    }
}

/// A value's sort key as `first` and `last` keep it, and as a key column sorts (0.1's
/// `_text_key`): text and errors by their folded text, then as written.
pub(super) fn text_key(used: &Used, t: &str) -> SortKey {
    match used {
        Used::Number(x) => SortKey::Number(*x),
        #[allow(clippy::cast_precision_loss)]
        Used::Moment(m) => SortKey::Number(*m as f64),
        Used::Value(Value::String(s)) if matches!(t, "text" | "error") => SortKey::Text(fold(s), s.clone()),
        Used::Value(Value::String(s)) => SortKey::Text(s.clone(), s.clone()),
        Used::Value(Value::Bool(b)) => SortKey::Bool(*b),
        Used::Value(v) => SortKey::Number(v.as_f64().unwrap_or(0.0)),
    }
}

/// A value's sort key as a key column's, or a rows table's, sorts (0.1's
/// `(TYPES.index(t), _text_key(key, t))`): its type's place, then its key -- a moment's by its
/// key (`None`: none), anything else by [`text_key`] of `shown`; `None` for a blank.
pub(super) fn typed_key(t: &str, part: Option<&Part>, shown: &Value) -> Option<SortKey> {
    if t == "blank" {
        return None;
    }
    let at = TYPES.iter().position(|x| *x == t).unwrap_or(TYPES.len());
    let key = match part {
        Some(Part::Moment(None)) => None,
        #[allow(clippy::cast_precision_loss)] // a moment's key is a whole count of ms
        Some(Part::Moment(Some(m))) => Some(Box::new(SortKey::Number(*m as f64))),
        _ => Some(Box::new(text_key(&Used::Value(shown.clone()), t))),
    };
    Some(SortKey::Typed(at, key))
}

/// A key for a distinct count: a number by its value, anything else as it is.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Distinct {
    Number(u64),
    Moment(i64),
    Text(String),
    Bool(bool),
    Other(String),
}

/// One measured column's state in one group (0.1's `_Acc`).
#[derive(Debug, Clone)]
pub(super) struct Acc {
    pub(super) runs: Runs,
    pub(super) count: usize,
    pub(super) partials: Option<Partials>,
    pub(super) low: Option<(Used, Value)>,
    pub(super) high: Option<(Used, Value)>,
    pub(super) first: Option<(SortKey, Value)>,
    pub(super) last: Option<(SortKey, Value)>,
    pub(super) kept: Option<Vec<f64>>,
    seen: Option<HashSet<Distinct>>,
    pub(super) excluded: Vec<(&'static str, usize)>,
    pub(super) elapsed: bool,
    keeps: Keeps,
}

impl Acc {
    fn new(keeps: Keeps) -> Acc {
        Acc {
            runs: Runs::default(),
            count: 0,
            partials: keeps.sum.then(Partials::new),
            low: None,
            high: None,
            first: None,
            last: None,
            kept: keeps.median.then(Vec::new),
            seen: keeps.distinct.then(HashSet::new),
            excluded: Vec::new(),
            elapsed: true,
            keeps,
        }
    }

    /// How many different values it holds.
    pub(super) fn distinct(&self) -> usize {
        self.seen.as_ref().map_or(0, HashSet::len)
    }
}

/// A group's state for one pivot value, or the group's without a pivot (0.1's `_Cell`).
#[derive(Debug, Clone)]
pub(super) struct Cell {
    pub(super) runs: Runs,
    pub(super) count: usize,
    /// The measured columns' states, in the plan's order.
    pub(super) accs: Vec<(usize, Acc)>,
}

/// A group's state (0.1's `_Group`): its rows used, and its cells by pivot value (one, of no
/// value, without a pivot).
#[derive(Debug, Clone, Default)]
pub(super) struct Group {
    /// Its key columns' values, as the first of its cells shows them.
    pub(super) shown: Vec<Value>,
    pub(super) runs: Runs,
    pub(super) count: usize,
    cells: Vec<(Option<PivotKey>, Cell)>,
}

impl Group {
    /// Its cell of pivot value `key` (`None` without a pivot), where it has rows.
    pub(super) fn cell(&self, key: Option<&PivotKey>) -> Option<&Cell> {
        self.cells.iter().find(|(k, _)| k.as_ref() == key).map(|(_, c)| c)
    }
}

/// What the second pass found (0.1's `_State`).
#[derive(Debug, Default)]
pub(super) struct State {
    /// The groups, in the order first met.
    pub(super) groups: Vec<(GroupKey, Group)>,
    index: HashMap<GroupKey, usize>,
    /// The pivot values met, in that order (without `pivot_values`).
    pub(super) pivots: Vec<PivotValue>,
    /// The pivot values met but not listed, in that order, with their rows.
    pub(super) unlisted: Vec<(PivotValue, usize)>,
    pub(super) matched: usize,
    pub(super) used: usize,
    runs: usize,
    kept: usize,
    pub(super) left_out: Vec<(String, Vec<(&'static str, Count)>)>,
    pub(super) excluded: Vec<(usize, Vec<(&'static str, Count)>)>,
    /// Per measured column, its text cells read as numbers or dates.
    pub(super) coerced: Vec<(usize, Count)>,
    /// Per group or pivot column, its text cells grouped as what they read as.
    pub(super) coerced_groups: Vec<(usize, Count)>,
    pub(super) cleaned: Vec<(usize, Count)>,
    pub(super) unmatched: Vec<(usize, Count)>,
    pub(super) not_compared: Vec<(String, Count)>,
    pub(super) loosened: Vec<(String, Count)>,
    pub(super) hidden: Count,
    /// The bins' text cells read as numbers or dates.
    pub(super) coerced_bins: Count,
    /// Per share measure's column: its total's partials, rows and count.
    pub(super) totals: Vec<(usize, (Partials, Runs, usize))>,
    pub(super) cache: Vec<(&'static str, i64)>,
    /// Per filter, what tells one that finds no rows: fed until a row matches.
    pub(super) watches: Vec<Watch>,
}

impl State {
    /// The group of `key`, if one was met.
    pub(super) fn group(&self, key: &GroupKey) -> Option<&Group> {
        let at = self.index.get(key)?;
        self.groups.get(*at).map(|(_, g)| g)
    }

    fn runs(&mut self, n: usize) -> Result<(), DeriveError> {
        self.runs += n;
        if self.runs > MAX_RUNS {
            return Err(DeriveError::new(
                "too_many_sources",
                format!(
                    "the sources would take more than {MAX_RUNS} ranges; filter the rows (where) or group them so that each group's rows are fewer runs"
                ),
                "from",
            ));
        }
        Ok(())
    }

    fn leave(&mut self, column: &str, reason: &'static str, value: &Read) {
        let reasons = entry(&mut self.left_out, &column.to_owned(), Vec::new);
        counted(entry(reasons, &reason, new_count), value.a());
    }
}

/// A cell as a group's key part (0.1's `_group_key`).
pub(super) fn group_part(value: &Read, date1904: bool) -> (&'static str, Part) {
    let t = TYPES.iter().copied().find(|x| *x == value.t()).unwrap_or("blank");
    let part = match t {
        "blank" => Part::Blank,
        "date" | "time" | "datetime" => Part::Moment(match key(&value.seen(), t, date1904) {
            Some(Key::Moment(m)) => Some(m),
            _ => None,
        }),
        _ => value_part(t, value.v()),
    };
    (t, part)
}

/// A value of type `t` (neither blank nor a moment) as a key part: by its value.
pub(super) fn value_part(t: &str, v: &Value) -> Part {
    match t {
        "number" | "percent" => Part::Number(number_bits(v.as_f64().unwrap_or(0.0))),
        "bool" => Part::Bool(v.as_bool().unwrap_or(false)),
        "text" => Part::Text(v.as_str().unwrap_or_default().to_owned()),
        _ => Part::Other(v.to_string()),
    }
}

/// Where a row's pivot value puts it (0.1's pivot part of `_second_pass`).
enum Placed {
    /// No pivot: the group's one cell.
    Whole,
    /// The cell of this pivot value.
    Cell(PivotKey),
    /// A value not listed: the row's group is kept, the row left out.
    Unlisted,
}

/// What `value` counts as in a column of type `t`: a number, a moment's key, the value
/// itself; text the caller coerces as what it reads as (a number in a `number` column, a
/// date in a `date` or `datetime` one); `None` when it is left out.
fn usable(value: &Read, t: &str, date1904: bool, coercing: &Coercing<'_>) -> Option<Used> {
    if value.t() != t {
        if !coercing.opted(value) {
            return None;
        }
        let text = value.v().as_str()?;
        return match (t, value.issue()) {
            ("number", Some("number_as_text")) => match value.number {
                Numeral::Pass => text_number(text, coercing.numbers),
                Numeral::Own(x) | Numeral::Unknown(x) => x,
            }
            .map(Used::Number),
            ("date" | "datetime", Some("date_as_text")) => text_date(text, &coercing.dates)
                .and_then(|shown| iso_key(&shown, t, date1904))
                .map(Used::Moment),
            _ => None,
        };
    }
    if NUMBERS.contains(&t) {
        return value.v().as_f64().map(Used::Number);
    }
    if MOMENTS.contains(&t) {
        return match key(&value.seen(), t, date1904) {
            Some(Key::Moment(m)) => Some(Used::Moment(m)),
            _ => None,
        };
    }
    // a blank column's blanks are no values (0.1's `_use` gives `None`)
    (!value.v().is_null()).then(|| Used::Value(value.v().clone()))
}

/// A cell's value as a measure or group gives it (0.1's `_shown`): its own, or a coerced
/// one's as read (a number; a date as ISO 8601).
fn shown(value: &Read, used: &Used, t: &str, date1904: bool) -> Value {
    if value.t() == t {
        return value.v().clone();
    }
    match used {
        Used::Number(x) => Value::from(*x),
        Used::Moment(m) => {
            let serial = if t == "date" {
                #[allow(clippy::cast_precision_loss)] // a day's serial is well under 2^53
                let day = *m as f64;
                day
            } else {
                Ratio::of(*m, MS_PER_DAY).map_or(f64::NAN, |r| r.to_f64())
            };
            let kind = match t {
                "date" => FormatKind::Date,
                "time" => FormatKind::Time,
                _ => FormatKind::DateTime,
            };
            serial_text(serial, kind, date1904, false).map_or(Value::Null, Value::from)
        }
        Used::Value(v) => v.clone(),
    }
}

/// Why `value` is left out of a measure of a `t` column (0.1's `_reason`).
fn reason(value: &Read, t: &str) -> &'static str {
    let issue = value.issue();
    if issue == Some("no_cached_value") {
        "no_cached_value"
    } else if value.t() == "blank" {
        "blank"
    } else if value.t() == "error" {
        "error"
    } else if issue == Some("number_as_text") && NUMBERS.contains(&t) {
        "number_as_text"
    } else if issue == Some("date_as_text") && MOMENTS.contains(&t) {
        "date_as_text"
    } else {
        "wrong_type"
    }
}

/// The second pass (0.1's `_second_pass`).
///
/// # Errors
/// A limit passed; a part that cannot be read.
pub(super) fn second_pass(plan: &Plan, rows: &dyn Rows, coercing: &Coercing<'_>) -> Result<State, Stop> {
    let mut pass = Pass::new(plan, coercing);
    let read = plan.read();
    for position in 1..=rows.count() {
        let mut cells: Vec<(usize, Read)> = Vec::with_capacity(read.len());
        for o in &read {
            cells.push((*o, rows.value(position, *o)?));
        }
        pass.row(&cells)?;
    }
    Ok(pass.state)
}

/// The second pass under way: the plan, what it keeps, the share measures' columns and the
/// loose tests that loosen.
pub(super) struct Pass<'p> {
    plan: &'p Plan,
    coercing: &'p Coercing<'p>,
    state: State,
    shares: Vec<usize>,
    loose: Vec<usize>,
}

/// One row's cells, by column: those a pass reads.
type Cells = [(usize, Read)];

fn cell(cells: &Cells, offset: usize) -> Option<&Read> {
    cells.iter().find(|(o, _)| *o == offset).map(|(_, v)| v)
}

/// A row's cells as a filter looks them up: some columns' (a pass's [`Cells`]), or every
/// column's in order (a rows table's row).
pub(super) trait RowCells {
    /// The cell of column `offset`, where it was read.
    fn at(&self, offset: usize) -> Option<&Read>;
    /// Every cell read, with its column, in order.
    fn each(&self) -> impl Iterator<Item = (usize, &Read)>;
}

impl RowCells for Cells {
    fn at(&self, offset: usize) -> Option<&Read> {
        cell(self, offset)
    }

    fn each(&self) -> impl Iterator<Item = (usize, &Read)> {
        self.iter().map(|(o, v)| (*o, v))
    }
}

impl RowCells for [Read] {
    fn at(&self, offset: usize) -> Option<&Read> {
        self.get(offset)
    }

    fn each(&self) -> impl Iterator<Item = (usize, &Read)> {
        self.iter().enumerate()
    }
}

impl<'p> Pass<'p> {
    /// A pass of `plan`, its text read as `coercing` opts in to.
    pub(super) fn new(plan: &'p Plan, coercing: &'p Coercing<'p>) -> Pass<'p> {
        let mut state = State {
            watches: Watch::each(&plan.tests),
            ..State::default()
        };
        let shares: Vec<usize> = plan
            .measures
            .iter()
            .filter(|m| m.function == "share")
            .filter_map(|m| m.offset)
            .collect();
        for o in &shares {
            if !state.totals.iter().any(|(x, _)| x == o) {
                state.totals.push((*o, (Partials::new(), Runs::default(), 0)));
            }
        }
        // the loose tests that loosen: their columns' counts, made in order
        let loose: Vec<usize> = plan
            .tests
            .iter()
            .enumerate()
            .filter(|(_, t)| t.loose && LOOSENED.contains(&t.op) && matches!(plan.type_of(t.offset), "text" | "list"))
            .map(|(i, _)| i)
            .collect();
        for i in &loose {
            if let Some(test) = plan.tests.get(*i) {
                entry(&mut state.loosened, &test.column, new_count);
            }
        }
        Pass {
            plan,
            coercing,
            state,
            shares,
            loose,
        }
    }

    /// What the pass kept.
    pub(super) fn state(self) -> State {
        self.state
    }

    /// Whether a row meets the filters: its cells counted first (the cells a declared rule
    /// changed, the formula caches read), then, when it passes, counted as matched and under
    /// each column whose loose filter it passed only loosely.
    pub(super) fn filtered<C: RowCells + ?Sized>(&mut self, cells: &C) -> bool {
        self.tally(cells);
        if !self.passes(cells) {
            return false;
        }
        self.state.matched += 1;
        self.loosened(cells);
        true
    }

    /// One row: counted, filtered, grouped and measured.
    fn row(&mut self, cells: &Cells) -> Result<(), Stop> {
        if !self.filtered(cells) {
            return Ok(());
        }
        let Some(mut parts) = self.parts(cells) else {
            return Ok(());
        };
        if let Some(bins) = &self.plan.bins {
            let Some(index) = self.bin(bins, cells) else {
                return Ok(());
            };
            parts.push((("bin", Part::Bin(index)), Value::Null));
        }
        let placed = match &self.plan.pivot {
            None => Placed::Whole,
            Some(pivot) => match self.placed(pivot, cells)? {
                Some(placed) => placed,
                None => return Ok(()),
            },
        };
        let unlisted = matches!(placed, Placed::Unlisted);
        if !unlisted {
            self.state.used += 1;
            if let Some((_, value)) = cells.iter().find(|(_, v)| v.flag("hidden")) {
                counted(&mut self.state.hidden, value.a());
            }
        }
        let at = self.group_at(parts)?;
        let key = match placed {
            // the listed columns are fixed, and so are the groups: a group of unlisted
            // values only is a row of empty cells (its rows left out, counted)
            Placed::Unlisted => return Ok(()),
            Placed::Whole => None,
            Placed::Cell(key) => Some(key),
        };
        let number = cells.first().map_or(0, |(_, v)| v.row);
        self.measure(at, key, number, cells)
    }

    /// The cells a declared rule changed, and the formula caches read: every row's.
    fn tally<C: RowCells + ?Sized>(&mut self, cells: &C) {
        let state = &mut self.state;
        for (o, value) in cells.each() {
            if value.cleaned {
                counted(entry(&mut state.cleaned, &o, new_count), value.a());
                if value.unmatched {
                    counted(entry(&mut state.unmatched, &o, new_count), value.a());
                }
            }
            if let Some(status) = value.json.get("cache").and_then(Value::as_str) {
                let status: &'static str = match status {
                    "cached_unverified" => "cached_unverified",
                    "calculated" => "calculated",
                    "invalidated" => "invalidated",
                    _ => "absent",
                };
                *entry(&mut state.cache, &status, || 0) += 1;
                if value.flag("external") {
                    *entry(&mut state.cache, &"external", || 0) += 1;
                }
            }
        }
    }

    /// Whether the row meets every filter; a cell of another type than its column's never
    /// passes, and is counted as not compared.
    fn passes<C: RowCells + ?Sized>(&mut self, cells: &C) -> bool {
        let mut passed = true;
        let (date1904, watching) = (self.plan.date1904, self.state.matched == 0);
        for (i, test) in self.plan.tests.iter().enumerate() {
            let Some(value) = cells.at(test.offset) else {
                continue;
            };
            let t = self.plan.type_of(test.offset);
            let met = (watching || passed) && test.passes(&value.seen(), date1904);
            if let Some(watch) = self.state.watches.get_mut(i).filter(|_| watching) {
                watch.see(&value.seen(), met, date1904);
            }
            if test.compares && value.t() != "blank" && value.t() != t {
                counted(entry(&mut self.state.not_compared, &test.column, new_count), value.a());
                passed = false;
            } else {
                passed &= met;
            }
        }
        passed
    }

    /// A matching row counted under each column whose loose filter it passed only loosely.
    fn loosened<C: RowCells + ?Sized>(&mut self, cells: &C) {
        let mut seen: Vec<&str> = Vec::new();
        for i in &self.loose {
            let Some(test) = self.plan.tests.get(*i) else { continue };
            let Some(value) = cells.at(test.offset) else {
                continue;
            };
            if !seen.contains(&test.column.as_str()) && !test.exactly(&value.seen(), self.plan.date1904) {
                seen.push(&test.column);
                counted(entry(&mut self.state.loosened, &test.column, new_count), value.a());
            }
        }
    }

    /// The row's group key parts with the values shown; `None` for a row left out (a group
    /// cell without a cached value, or holding a list).
    fn parts(&mut self, cells: &Cells) -> Option<Vec<((&'static str, Part), Value)>> {
        let mut parts = Vec::with_capacity(self.plan.group.len());
        for (column, o) in &self.plan.group {
            let Some(value) = cell(cells, *o) else { continue };
            parts.push(self.keyed(column, *o, value)?);
        }
        Some(parts)
    }

    /// A group or pivot column's cell as a key part with the value shown; `None` for a row
    /// left out (a cell without a cached value, or holding a list).
    fn keyed(&mut self, column: &str, o: usize, value: &Read) -> Option<((&'static str, Part), Value)> {
        if value.issue() == Some("no_cached_value") || value.t() == "list" {
            let why = if value.t() == "list" {
                "wrong_type"
            } else {
                "no_cached_value"
            };
            self.state.leave(column, why, value);
            return None;
        }
        let (t, date1904) = (self.plan.type_of(o), self.plan.date1904);
        if value.t() != t && self.coercing.opted(value) {
            // a coerced column's text is grouped as what it reads as: its date's day
            let part = match usable(value, t, date1904, self.coercing) {
                Some(Used::Number(x)) => Some((Part::Number(number_bits(x)), Used::Number(x))),
                Some(Used::Moment(m)) => Some((Part::Moment(Some(m)), Used::Moment(m))),
                _ => None,
            };
            if let Some((part, used)) = part {
                counted(entry(&mut self.state.coerced_groups, &o, new_count), value.a());
                return Some(((t, part), shown(value, &used, t, date1904)));
            }
        }
        Some((group_part(value, date1904), value.v().clone()))
    }

    /// Where the row's pivot value puts it: its cell, or (not listed) out, named in the
    /// unlisted values; `None` for a row left out (as a group column's cell is).
    ///
    /// # Errors
    /// More pivot values than columns are made for, without `pivot_values`.
    fn placed(&mut self, pivot: &Pivot, cells: &Cells) -> Result<Option<Placed>, Stop> {
        let Some(value) = cell(cells, pivot.offset) else {
            return Ok(None);
        };
        let Some((key, v)) = self.keyed(&pivot.column, pivot.offset, value) else {
            return Ok(None);
        };
        let state = &mut self.state;
        if let Some(listed) = &pivot.listed {
            if listed.iter().any(|p| p.key == key) {
                return Ok(Some(Placed::Cell(key)));
            }
            state.leave(&pivot.column, "not_listed", value);
            if let Some((_, rows)) = state.unlisted.iter_mut().find(|(p, _)| p.key == key) {
                *rows += 1;
            } else if state.unlisted.len() < MAX_PIVOT_VALUES {
                state.unlisted.push((PivotValue { key, v }, 1));
            }
            return Ok(Some(Placed::Unlisted));
        }
        if !state.pivots.iter().any(|p| p.key == key) {
            if state.pivots.len() >= MAX_PIVOT_VALUES {
                return Err(DeriveError::new(
                    "too_many_columns",
                    format!(
                        "{} holds more than {MAX_PIVOT_VALUES} values to pivot; filter the rows (where) or group by it instead",
                        pivot.column
                    ),
                    "pivot",
                )
                .column(&pivot.column, None)
                .into());
            }
            state.pivots.push(PivotValue { key: key.clone(), v });
        }
        Ok(Some(Placed::Cell(key)))
    }

    /// The bin of the row's cell in the bins' column (0.1's bins part of `_second_pass`);
    /// `None` for a row left out: a cell of no use, or outside every bin.
    fn bin(&mut self, bins: &Bins, cells: &Cells) -> Option<usize> {
        let value = cell(cells, bins.offset)?;
        let (t, date1904) = (self.plan.type_of(bins.offset), self.plan.date1904);
        let Some(used) = usable(value, t, date1904, self.coercing) else {
            self.state.leave(&bins.column, reason(value, t), value);
            return None;
        };
        if value.t() != t {
            // read as what it reads as: counted, inside the bins or not (0.1)
            counted(&mut self.state.coerced_bins, value.a());
        }
        let index = bins.index(&used);
        if index.is_none() {
            self.state.leave(&bins.column, "outside_bins", value);
        }
        index
    }

    /// The group of `parts`, made when first met.
    fn group_at(&mut self, parts: Vec<((&'static str, Part), Value)>) -> Result<usize, Stop> {
        let state = &mut self.state;
        let (key, shown): (GroupKey, Vec<Value>) = parts.into_iter().unzip();
        if let Some(at) = state.index.get(&key) {
            return Ok(*at);
        }
        if state.groups.len() >= MAX_GROUPS {
            return Err(DeriveError::new(
                "too_many_groups",
                format!("more than {MAX_GROUPS} groups; filter the rows (where) or group by fewer columns"),
                "group_by",
            )
            .into());
        }
        let group = Group {
            shown,
            ..Group::default()
        };
        state.groups.push((key.clone(), group));
        state.index.insert(key, state.groups.len() - 1);
        Ok(state.groups.len() - 1)
    }

    /// The row's cells measured in group `at`, in its cell of pivot value `key` (sheet row
    /// `number`).
    fn measure(&mut self, at: usize, key: Option<PivotKey>, number: u32, cells: &Cells) -> Result<(), Stop> {
        let (plan, shares, coercing) = (self.plan, &self.shares, self.coercing);
        let mut added = 0;
        let mut kept = 0;
        {
            let State {
                groups,
                excluded,
                coerced,
                totals,
                ..
            } = &mut self.state;
            let Some((_, group)) = groups.get_mut(at) else {
                return Ok(());
            };
            added += group.runs.add(number);
            group.count += 1;
            let at = match group.cells.iter().position(|(k, _)| *k == key) {
                Some(at) => at,
                None => {
                    let accs = plan.measured.iter().map(|(o, k)| (*o, Acc::new(*k))).collect();
                    let made = Cell {
                        runs: Runs::default(),
                        count: 0,
                        accs,
                    };
                    group.cells.push((key, made));
                    group.cells.len() - 1
                }
            };
            let Some((_, cell_of)) = group.cells.get_mut(at) else {
                return Ok(());
            };
            added += cell_of.runs.add(number);
            cell_of.count += 1;
            for (o, acc) in &mut cell_of.accs {
                let Some(value) = cell(cells, *o) else { continue };
                let t = plan.type_of(*o);
                let Some(used) = usable(value, t, plan.date1904, coercing) else {
                    let why = reason(value, t);
                    *entry(&mut acc.excluded, &why, || 0) += 1;
                    let reasons = entry(excluded, o, Vec::new);
                    counted(entry(reasons, &why, new_count), value.a());
                    continue;
                };
                if value.t() != t {
                    counted(entry(coerced, o, new_count), value.a());
                }
                added += acc.runs.add(number);
                acc.count += 1;
                kept += add(acc, &used, value, (t, plan.date1904));
                if shares.contains(o) {
                    if let Some((_, (partials, runs, n))) = totals.iter_mut().find(|(x, _)| x == o) {
                        partials.add(used.float());
                        added += runs.add(number);
                        *n += 1;
                    }
                }
            }
        }
        self.state.runs(added)?;
        self.state.kept += kept;
        if self.state.kept > MAX_KEPT {
            return Err(DeriveError::new(
                "too_many_values",
                format!("medians and distinct counts would keep more than {MAX_KEPT} values; filter the rows (where)"),
                "measures",
            )
            .into());
        }
        Ok(())
    }
}

/// Adds a used value to `acc` (0.1's second pass, per measured cell); how many values it now
/// keeps more (a median's number, a new distinct key).
fn add(acc: &mut Acc, used: &Used, value: &Read, (t, date1904): (&str, bool)) -> usize {
    let mut kept = 0;
    if let Some(partials) = &mut acc.partials {
        partials.add(used.float());
    }
    if acc.keeps.extremes || acc.keeps.ends {
        let shown = shown(value, used, t, date1904);
        if acc.keeps.extremes {
            if acc.low.as_ref().is_none_or(|(low, _)| used.less(low)) {
                acc.low = Some((used.clone(), shown.clone()));
            }
            if acc.high.as_ref().is_none_or(|(high, _)| high.less(used)) {
                acc.high = Some((used.clone(), shown.clone()));
            }
        }
        if acc.keeps.ends {
            if acc.first.is_none() {
                acc.first = Some((text_key(used, t), shown.clone()));
            }
            acc.last = Some((text_key(used, t), shown));
        }
    }
    if t == "time" && !value.v().as_str().is_some_and(|v| v.starts_with("PT")) {
        acc.elapsed = false;
    }
    if let Some(numbers) = &mut acc.kept {
        numbers.push(used.float());
        kept += 1;
    }
    if let Some(seen) = &mut acc.seen {
        let key = match used {
            Used::Number(x) if ordered(t) => Distinct::Number(number_bits(*x)),
            Used::Moment(m) => Distinct::Moment(*m),
            Used::Number(x) => Distinct::Number(number_bits(*x)),
            Used::Value(Value::String(s)) => Distinct::Text(s.clone()),
            Used::Value(Value::Bool(b)) => Distinct::Bool(*b),
            Used::Value(Value::Number(n)) => Distinct::Number(number_bits(n.as_f64().unwrap_or(0.0))),
            Used::Value(other) => Distinct::Other(other.to_string()),
        };
        if seen.insert(key) {
            kept += 1;
        }
    }
    kept
}

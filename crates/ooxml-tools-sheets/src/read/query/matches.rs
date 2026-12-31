//! Owns: a query's pass over a table's or a dataset's rows (xlsx-agent 0.1.43's
//! `query.matches`, `dataset_matches`, `_settled`, `_SortKey`, `_sort_keys` and `_ordered`):
//! the filters and sort keys read from the tool's list forms, each row's filtered and sorted
//! values typed and counted, every column's type its majority, the tests checked against it,
//! the rows of that type that passed, in the sort's order, with what was not compared and
//! what matched only loosely.
//!
//! Must not: read a cell (the rows hand each value in) or page a result.

use super::filter::{key, test_of, Given, Key, Test, LOOSENED};
use super::watch::{settle, unmatched, Quoted, Watch};
use super::{Refused, Seen, FIRST, TYPES};
use ooxml_base::pystr::casefold;
use ooxml_tools::filters::Filters;
use ooxml_tools::ToolError;
use serde_json::{Map, Value};
use std::cmp::Ordering;

/// One value as a pass reads it: what a read gives of it (`a`, `t`, `v`, `serial`) and the
/// row it sorts by among the first addresses (its sheet row, or a dataset row's position).
#[derive(Debug, Clone)]
pub(crate) struct Typed {
    pub(crate) json: Map<String, Value>,
    pub(crate) row: u64,
}

impl Typed {
    fn seen(&self) -> Seen<'_> {
        Seen::of(&self.json)
    }

    fn a(&self) -> &str {
        self.json.get("a").and_then(Value::as_str).unwrap_or_default()
    }
}

/// The rows a query passes over: a table's or region's data rows, or a dataset's.
pub(crate) trait Rows {
    /// The columns, as the rows spell them.
    fn columns(&self) -> &[String];
    /// The position (from 0) of the column called `name`, matched case aside; refused naming
    /// the columns there are.
    ///
    /// # Errors
    /// No column of that name.
    fn column(&self, name: &str) -> Result<usize, ToolError>;
    /// How many rows there are.
    fn count(&self) -> usize;
    /// The value at row `position` (from 1) and column `offset` (from 0).
    ///
    /// # Errors
    /// A part that cannot be read.
    fn value(&self, position: usize, offset: usize) -> Result<Typed, ToolError>;
    /// Whether dates count from 1904.
    fn date1904(&self) -> bool;
    /// Whether no rows at all match without the filters being checked (a sheet's region
    /// without data rows; a dataset's filters are checked even then).
    fn none_unchecked(&self) -> bool;
}

/// A filter as the tool's list form gives it.
#[derive(Debug, Clone)]
pub(crate) struct Filter<'a> {
    pub(crate) column: &'a str,
    pub(crate) op: &'a str,
    pub(crate) value: Option<&'a Value>,
    pub(crate) values: Option<&'a [Value]>,
    pub(crate) loose: bool,
}

/// A sort key as the tool gives it.
#[derive(Debug, Clone)]
pub(crate) struct SortBy<'a> {
    pub(crate) column: &'a str,
    pub(crate) desc: bool,
}

/// How many, and the first addresses (0.1's `profile.Count`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Count {
    pub(crate) count: usize,
    pub(crate) first: Vec<String>,
}

impl Count {
    pub(crate) fn json(&self) -> Value {
        serde_json::json!({"count": self.count, "first": self.first})
    }
}

/// What a pass found (0.1's `Matches`, its rows by position from 1).
#[derive(Debug, Clone, Default)]
pub(crate) struct Matches {
    pub(crate) rows: Vec<usize>,
    pub(crate) types: Vec<(String, &'static str)>,
    pub(crate) not_compared: Vec<(String, Count)>,
    pub(crate) loosened: Vec<(String, Count)>,
    pub(crate) notes: Vec<String>,
    /// The values read without their quotes, and, where no row is found, the filters that
    /// find none.
    pub(crate) filters: Filters,
}

/// A value's sort key, were its type its column's.
#[derive(Debug, Clone)]
enum SortValue {
    Blank,
    Of(&'static str, Option<Ordered>),
}

#[derive(Debug, Clone)]
enum Ordered {
    Number(f64),
    Moment(i64),
    Text(String, String),
    Bool(bool),
    List(Vec<(String, String)>),
}

fn compare(a: &Ordered, b: &Ordered) -> Ordering {
    match (a, b) {
        (Ordered::Number(x), Ordered::Number(y)) => x.partial_cmp(y).unwrap_or(Ordering::Equal),
        (Ordered::Moment(x), Ordered::Moment(y)) => x.cmp(y),
        (Ordered::Text(f, t), Ordered::Text(g, u)) => f.cmp(g).then_with(|| t.cmp(u)),
        (Ordered::Bool(x), Ordered::Bool(y)) => x.cmp(y),
        (Ordered::List(x), Ordered::List(y)) => x.cmp(y),
        _ => Ordering::Equal,
    }
}

/// A type name as the pass keeps it.
fn interned(t: &str) -> &'static str {
    TYPES.iter().copied().find(|x| *x == t).unwrap_or("blank")
}

struct SortKey {
    column: String,
    offset: usize,
    desc: bool,
}

impl SortKey {
    fn key(&self, value: &Seen<'_>, date1904: bool) -> SortValue {
        let t = interned(value.t);
        if t == "blank" {
            return SortValue::Blank;
        }
        let ordered = key(value, t, date1904).map(|k| match k {
            Key::Number(n) => Ordered::Number(n),
            Key::Moment(m) => Ordered::Moment(m),
            Key::Text(text) if t == "text" => Ordered::Text(casefold(&text), text),
            Key::Text(text) => Ordered::Text(text.clone(), text),
            Key::Bool(b) => Ordered::Bool(b),
            Key::List(items) => Ordered::List(items.into_iter().map(|i| (casefold(&i), i)).collect()),
        });
        SortValue::Of(t, ordered)
    }
}

/// One matching row as the pass keeps it.
struct Found {
    position: usize,
    /// The type of each comparing test's value.
    types: Vec<&'static str>,
    keys: Vec<SortValue>,
    /// The loose tests it passes only loosely: each column, with its value's address.
    loosely: Vec<(String, String)>,
}

/// `cell`'s type counted in `tally`, with its address among the first.
fn count_type(tally: &mut Counted, cell: &Typed) {
    let t = interned(cell.seen().t);
    if t == "blank" {
        return;
    }
    match tally.iter_mut().find(|(x, _, _)| *x == t) {
        Some(entry) => {
            entry.1 += 1;
            if entry.2.len() < FIRST {
                entry.2.push((cell.a().to_owned(), cell.row));
            }
        }
        None => tally.push((t, 1, vec![(cell.a().to_owned(), cell.row)])),
    }
}

/// Per filtered or sorted column: each type met (in the order met), its count and first
/// values (address, row).
type Counted = Vec<(&'static str, usize, Vec<(String, u64)>)>;

/// The tests of `filters`, each column found.
fn tests_of(rows: &dyn Rows, filters: &[Filter<'_>]) -> Result<Vec<Test>, Refused> {
    let mut tests = Vec::with_capacity(filters.len());
    for filter in filters {
        let offset = rows.column(filter.column).map_err(Refused::Tool)?;
        let name = rows.columns().get(offset).cloned().unwrap_or_default();
        tests.push(
            test_of(&Given {
                name,
                offset,
                op: filter.op,
                value: filter.value,
                values: filter.values,
                loose: filter.loose,
            })
            .map_err(Refused::Query)?,
        );
    }
    Ok(tests)
}

/// The sort keys of `sort`, each column found.
fn keys_of(rows: &dyn Rows, sort: &[SortBy<'_>]) -> Result<Vec<SortKey>, Refused> {
    let mut keys = Vec::with_capacity(sort.len());
    for by in sort {
        let offset = rows.column(by.column).map_err(Refused::Tool)?;
        let column = rows.columns().get(offset).cloned().unwrap_or_default();
        keys.push(SortKey {
            column,
            offset,
            desc: by.desc,
        });
    }
    Ok(keys)
}

/// The matching rows of `rows` in order (0.1's `matches` and `dataset_matches`).
///
/// # Errors
/// A filter or sort key of the wrong form, a column there is not, a test its column's type
/// does not take; a value that cannot be read.
pub(crate) fn matches(rows: &dyn Rows, filters: &[Filter<'_>], sort: &[SortBy<'_>]) -> Result<Matches, Refused> {
    let mut tests = tests_of(rows, filters)?;
    let keys = keys_of(rows, sort)?;
    let count = rows.count();
    if count == 0 && rows.none_unchecked() {
        return Ok(Matches::default());
    }
    if tests.is_empty() && keys.is_empty() {
        return Ok(Matches {
            rows: (1..=count).collect(),
            ..Matches::default()
        });
    }
    let date1904 = rows.date1904();
    let mut quoted: Vec<Quoted> = Quoted::of(&tests);
    settle(&mut quoted, count, date1904, |position, offset| {
        rows.value(position, offset).map(|v| v.json)
    })
    .map_err(Refused::Tool)?;
    let unquoted = Quoted::read(quoted, &mut tests);
    // fed until a row passes: only a pass that finds nothing is told of its filters
    let mut watches = Some(Watch::each(&tests));
    let mut offsets: Vec<usize> = tests
        .iter()
        .map(|t| t.offset)
        .chain(keys.iter().map(|k| k.offset))
        .collect();
    offsets.sort_unstable();
    offsets.dedup();
    let mut counted: Vec<Counted> = vec![Vec::new(); offsets.len()];
    let slot = |offset: usize| offsets.iter().position(|o| *o == offset).unwrap_or(0);
    let mut found: Vec<Found> = Vec::new();
    for position in 1..=count {
        let mut cells: Vec<Typed> = Vec::with_capacity(offsets.len());
        for offset in &offsets {
            cells.push(rows.value(position, *offset).map_err(Refused::Tool)?);
        }
        for (cell, tally) in cells.iter().zip(counted.iter_mut()) {
            count_type(tally, cell);
        }
        let cell = |offset: usize| cells.get(slot(offset));
        let seen = |test: &Test| cell(test.offset).map(Typed::seen);
        let passes = match &mut watches {
            Some(watches) => Watch::row(watches, &tests, seen, date1904),
            None => tests.iter().all(|t| seen(t).is_some_and(|c| t.passes(&c, date1904))),
        };
        if !passes {
            continue;
        }
        watches = None;
        let type_of = |offset: usize| cell(offset).map_or("blank", |c| interned(c.seen().t));
        found.push(Found {
            position,
            types: tests.iter().filter(|t| t.compares).map(|t| type_of(t.offset)).collect(),
            keys: keys
                .iter()
                .map(|k| cell(k.offset).map_or(SortValue::Blank, |c| k.key(&c.seen(), date1904)))
                .collect(),
            loosely: tests
                .iter()
                .filter(|t| t.loose)
                .filter_map(|t| {
                    let c = cell(t.offset)?;
                    (!t.exactly(&c.seen(), date1904)).then(|| (t.column.clone(), c.a().to_owned()))
                })
                .collect(),
        });
    }
    let mut found = settled(rows, &tests, &keys, &offsets, &counted, found, date1904)?;
    found.filters.unquoted = unquoted;
    if found.rows.is_empty() {
        // rows passed, and each was dropped for a value of another type than its column's
        let watches = match watches {
            Some(watches) => watches,
            None => watched(rows, &tests).map_err(Refused::Tool)?,
        };
        let types = &found.types;
        let type_of = |t: &Test| types.iter().find(|(c, _)| *c == t.column).map_or("blank", |(_, t)| *t);
        let of = tests.iter().map(|t| (t, type_of(t))).zip(&watches);
        (found.filters.unmatched, found.filters.together) = unmatched(of);
    }
    Ok(found)
}

/// The watches of `tests` over every row of `rows`: a pass of its own.
fn watched(rows: &dyn Rows, tests: &[Test]) -> Result<Vec<Watch>, ToolError> {
    let (mut watches, date1904) = (Watch::each(tests), rows.date1904());
    for position in 1..=rows.count() {
        for (test, watch) in tests.iter().zip(&mut watches) {
            let value = rows.value(position, test.offset)?;
            watch.see(&value.seen(), test.passes(&value.seen(), date1904), date1904);
        }
    }
    Ok(watches)
}

/// The pass's end (0.1's `_settled`; see the module's notes).
fn settled(
    rows: &dyn Rows,
    tests: &[Test],
    keys: &[SortKey],
    offsets: &[usize],
    counted: &[Counted],
    found: Vec<Found>,
    date1904: bool,
) -> Result<Matches, Refused> {
    let majority = |tally: &Counted| {
        tally
            .iter()
            .filter(|(t, n, _)| *n > 0 && *t != "blank")
            .max_by(|a, b| {
                a.1.cmp(&b.1).then_with(|| {
                    let at = |t: &str| TYPES.iter().position(|x| *x == t).unwrap_or(usize::MAX);
                    at(b.0).cmp(&at(a.0))
                })
            })
            .map_or("blank", |(t, _, _)| *t)
    };
    let columns = rows.columns();
    let types: Vec<(String, &'static str)> = offsets
        .iter()
        .zip(counted)
        .map(|(o, tally)| (columns.get(*o).cloned().unwrap_or_default(), majority(tally)))
        .collect();
    let type_of = |column: &str| types.iter().find(|(c, _)| c == column).map_or("blank", |(_, t)| *t);
    for test in tests {
        test.check(type_of(&test.column), date1904).map_err(Refused::Query)?;
    }
    let typed: Vec<&Test> = tests.iter().filter(|t| t.compares).collect();
    let wanted: Vec<&'static str> = typed.iter().map(|t| type_of(&t.column)).collect();
    let mut kept: Vec<Found> = found.into_iter().filter(|f| f.types == wanted).collect();
    for (index, by) in keys.iter().enumerate().rev() {
        kept = ordered(kept, index, type_of(&by.column), by.desc);
    }
    let not_compared = not_compared(&typed, offsets, counted, &type_of);
    let mut notes: Vec<String> = Vec::new();
    for test in tests {
        for note in test.notes(type_of(&test.column)) {
            if !notes.contains(&note) {
                notes.push(note);
            }
        }
    }
    let loosened = loosened(tests, &kept, &type_of);
    Ok(Matches {
        rows: kept.iter().map(|f| f.position).collect(),
        types,
        not_compared,
        loosened,
        notes,
        filters: Filters::default(),
    })
}

/// `rows` stably sorted by sort key `index`: the values of the column's type first, in
/// order; then those of other types; then blanks.
fn ordered(rows: Vec<Found>, index: usize, column_type: &str, desc: bool) -> Vec<Found> {
    let (mut own, mut other, mut blank) = (Vec::new(), Vec::new(), Vec::new());
    for entry in rows {
        match entry.keys.get(index) {
            Some(SortValue::Of(t, Some(_))) if *t == column_type => own.push(entry),
            Some(SortValue::Of(..)) => other.push(entry),
            _ => blank.push(entry),
        }
    }
    own.sort_by(|a, b| {
        let ordering = match (sort_value(a, index), sort_value(b, index)) {
            (Some(x), Some(y)) => compare(x, y),
            _ => Ordering::Equal,
        };
        if desc {
            ordering.reverse()
        } else {
            ordering
        }
    });
    own.extend(other);
    own.extend(blank);
    own
}

/// A row's sort key `index`, where its value is of a type with a key.
fn sort_value(found: &Found, index: usize) -> Option<&Ordered> {
    match found.keys.get(index) {
        Some(SortValue::Of(_, Some(key))) => Some(key),
        _ => None,
    }
}

/// Per comparing test's column, the values of another type than the column's, never
/// matched: how many, with the first addresses in row order.
fn not_compared(
    typed: &[&Test],
    offsets: &[usize],
    counted: &[Counted],
    type_of: &dyn Fn(&str) -> &'static str,
) -> Vec<(String, Count)> {
    let mut not_compared: Vec<(String, Count)> = Vec::new();
    for test in typed {
        if not_compared.iter().any(|(c, _)| *c == test.column) {
            continue;
        }
        let at = offsets.iter().position(|o| *o == test.offset).unwrap_or(0);
        let own = type_of(&test.column);
        let others: Vec<_> = counted
            .get(at)
            .into_iter()
            .flatten()
            .filter(|(t, _, _)| *t != own)
            .collect();
        if !others.is_empty() {
            let mut firsts: Vec<&(String, u64)> = others.iter().flat_map(|(_, _, f)| f.iter()).collect();
            firsts.sort_by_key(|(_, row)| *row);
            not_compared.push((
                test.column.clone(),
                Count {
                    count: others.iter().map(|(_, n, _)| n).sum(),
                    first: firsts.into_iter().take(FIRST).map(|(a, _)| a.clone()).collect(),
                },
            ));
        }
    }
    not_compared
}

/// Per column a loose test loosens, the matching rows that match only loosely.
fn loosened(tests: &[Test], kept: &[Found], type_of: &dyn Fn(&str) -> &'static str) -> Vec<(String, Count)> {
    let mut loosening: Vec<&str> = Vec::new();
    for test in tests {
        if test.loose
            && LOOSENED.contains(&test.op)
            && matches!(type_of(&test.column), "text" | "list")
            && !loosening.contains(&test.column.as_str())
        {
            loosening.push(&test.column);
        }
    }
    loosening
        .into_iter()
        .map(|column| {
            let mut count = Count {
                count: 0,
                first: Vec::new(),
            };
            for entry in kept {
                if let Some((_, a)) = entry.loosely.iter().find(|(c, _)| c == column) {
                    count.count += 1;
                    if count.first.len() < FIRST {
                        count.first.push(a.clone());
                    }
                }
            }
            (column.to_owned(), count)
        })
        .collect()
}

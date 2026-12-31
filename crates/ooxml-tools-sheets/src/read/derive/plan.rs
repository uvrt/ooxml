//! Owns: a derive's arguments checked before anything is read (xlsx-agent 0.1.43's
//! `derive._Plan`, `_measures`, `_names`, `_digits`; its `DeriveError` as [`DeriveError`]):
//! the filters, the group columns, the measures with their names, the column a row is
//! counted in, the columns each pass reads; and once the types are known
//! ([`Plan::check_types`]), every refusal the types call for, before anything is computed.
//!
//! Must not: read a cell: the passes hand the types in.

use super::super::query::filter::{test_of, Given, Test};
use super::super::query::watch::{settle, Quoted};
use super::super::query::{Count, QueryError, TYPES};
use super::bins::{Bins, BinsArgs};
use super::pass::{Rows, LOCALE_NUMBER};
use super::pivot::Pivot;
use crate::call::Asked;
use ooxml_base::pyfmt::repr_str;
use ooxml_tools::{Failure, Refusal, ToolError, TryCall, WayOut};
use serde_json::{Map, Value};

/// Every measure function.
pub(super) const FUNCTIONS: [&str; 10] = [
    "count", "sum", "mean", "median", "min", "max", "first", "last", "share", "distinct",
];

/// The types of a number.
pub(super) const NUMBERS: [&str; 2] = ["number", "percent"];
/// The types of a moment.
pub(super) const MOMENTS: [&str; 3] = ["date", "time", "datetime"];
/// The types with an order.
const ORDERED: [&str; 5] = ["number", "percent", "date", "time", "datetime"];
/// The types of a cell's own value (every type but `list`).
const CELL_TYPES: [&str; 9] = [
    "number", "percent", "date", "time", "datetime", "text", "bool", "error", "blank",
];

/// The functions that count rows without a column.
const ROW_FUNCTIONS: [&str; 2] = ["count", "share"];

/// Why a cell is left out of a measure, or a row out of the groups, in the order results
/// list them.
pub(super) const REASONS: [&str; 8] = [
    "blank",
    "no_cached_value",
    "error",
    "number_as_text",
    "date_as_text",
    "wrong_type",
    "outside_bins",
    "not_listed",
];

/// The most measures in one derive.
const MAX_MEASURES: usize = 50;
/// The most decimals `round` takes, either way.
const MAX_DIGITS: i64 = 15;

/// The column types `function` takes.
pub(super) fn types_of(function: &str) -> &'static [&'static str] {
    match function {
        "count" => &TYPES,
        "sum" | "share" => &NUMBERS,
        "mean" | "median" | "min" | "max" => &ORDERED,
        _ => &CELL_TYPES,
    }
}

/// Whether `t` is ordered (a number or a moment).
pub(super) fn ordered(t: &str) -> bool {
    ORDERED.contains(&t)
}

/// A derive refused (0.1's `DeriveError`, a `QueryError`): `code` says why, `field` the
/// argument at fault; the message names columns, functions and types, never a value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct DeriveError(Box<Fault>);

/// What a refused derive says (see [`DeriveError`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Fault {
    pub(super) code: &'static str,
    pub(super) message: String,
    pub(super) field: &'static str,
    pub(super) column: Option<String>,
    pub(super) column_type: Option<String>,
    pub(super) options: Vec<String>,
    /// A text column's cells that read as another type: the issue and its cells.
    pub(super) issue: Option<(&'static str, Count)>,
}

impl std::ops::Deref for DeriveError {
    type Target = Fault;

    fn deref(&self) -> &Fault {
        &self.0
    }
}

impl DeriveError {
    pub(super) fn new(code: &'static str, message: impl Into<String>, field: &'static str) -> DeriveError {
        DeriveError(Box::new(Fault {
            code,
            message: message.into(),
            field,
            column: None,
            column_type: None,
            options: Vec::new(),
            issue: None,
        }))
    }

    pub(super) fn issue(mut self, issue: Option<(&'static str, Count)>) -> DeriveError {
        self.0.issue = issue;
        self
    }

    /// The refusal of a sort by no column of the rows, saying what gives a count of them (a
    /// sort alone was one: decision derive-sort-top-rows-2026-12-24).
    pub(super) fn counting(mut self) -> DeriveError {
        self.0
            .message
            .push_str("; for a count of the rows give measures [{fn: count}]");
        self
    }

    pub(super) fn options<S: Into<String>>(mut self, options: impl IntoIterator<Item = S>) -> DeriveError {
        self.0.options = options.into_iter().map(Into::into).collect();
        self
    }

    pub(super) fn column(mut self, column: &str, column_type: Option<&str>) -> DeriveError {
        self.0.column = Some(column.to_owned());
        self.0.column_type = column_type.map(str::to_owned);
        self
    }

    /// As a tool error (0.1's `tool_error` of a `QueryError`): `wrong_type` refused, the
    /// limits a limit, the rest invalid arguments; the library's code, column, column type
    /// and stored-as-text cells in `details`. Where 0.1 offered no options, the way out is
    /// the call made again without the field.
    pub(super) fn tool_error(self, asked: Asked<'_>) -> ToolError {
        let fault = *self.0;
        let options: Vec<String> = fault.options.into_iter().take(50).collect();
        let way_out = WayOut::names(options.iter().cloned()).unwrap_or_else(|| {
            let mut arguments = asked.arguments.clone();
            arguments.remove(fault.field);
            WayOut::call(TryCall {
                tool: asked.tool.to_owned(),
                arguments,
                fill: Vec::new(),
            })
        });
        let error = if fault.code.starts_with("too_many_") {
            ToolError::failure(Failure::Limit, fault.message).with_way_out(way_out)
        } else {
            let code = if fault.code == "wrong_type" {
                Refusal::Refused
            } else {
                Refusal::InvalidArguments
            };
            ToolError::refusal(code, fault.message, way_out)
        };
        let mut error = error.at(fault.field).with_detail("code", Value::from(fault.code));
        if let Some(column) = fault.column {
            error = error.with_detail("column", Value::from(column));
        }
        if let Some(column_type) = fault.column_type {
            error = error.with_detail("column_type", Value::from(column_type));
        }
        if let Some((issue, cells)) = fault.issue {
            error = error
                .with_detail("issue", Value::from(issue))
                .with_detail("cells", cells.json());
        }
        error
    }
}

impl From<QueryError> for DeriveError {
    fn from(error: QueryError) -> DeriveError {
        DeriveError(Box::new(Fault {
            code: error.code,
            message: error.message.clone(),
            field: error.field,
            column: error.column.clone(),
            column_type: error.column_type.clone(),
            options: error.valid_options.clone(),
            issue: None,
        }))
    }
}

/// Why a plan was not made: a derive refused, or a tool error (a column there is not).
#[derive(Debug)]
pub(super) enum Stop {
    Derive(DeriveError),
    Tool(ToolError),
}

impl From<DeriveError> for Stop {
    fn from(error: DeriveError) -> Stop {
        Stop::Derive(error)
    }
}

impl From<ToolError> for Stop {
    fn from(error: ToolError) -> Stop {
        Stop::Tool(error)
    }
}

impl From<QueryError> for Stop {
    fn from(error: QueryError) -> Stop {
        Stop::Derive(error.into())
    }
}

impl Stop {
    pub(super) fn tool_error(self, asked: Asked<'_>) -> ToolError {
        match self {
            Stop::Derive(error) => error.tool_error(asked),
            Stop::Tool(error) => error,
        }
    }
}

/// What the measures of one column keep, per group.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Keeps {
    pub(super) sum: bool,
    pub(super) extremes: bool,
    pub(super) ends: bool,
    pub(super) median: bool,
    pub(super) distinct: bool,
}

/// One measure: its function, column (as the table spells it, at `offset`) and name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Measure {
    pub(super) function: &'static str,
    pub(super) column: Option<String>,
    pub(super) offset: Option<usize>,
    pub(super) name: String,
}

/// The table's columns, as a plan looks them up.
pub(super) trait Columns {
    /// The columns, as the table spells them.
    fn names(&self) -> &[String];
    /// The position (from 0) of the column called `name`, case aside.
    ///
    /// # Errors
    /// No such column (`not_found`, with the nearest).
    fn index(&self, name: &str) -> Result<usize, ToolError>;
}

/// A derive's arguments, checked.
pub(super) struct Plan {
    pub(super) tests: Vec<Test>,
    /// The group columns, as the table spells them, and their offsets.
    pub(super) group: Vec<(String, usize)>,
    pub(super) measures: Vec<Measure>,
    /// The bins, if any.
    pub(super) bins: Option<Bins>,
    /// The pivot, if any.
    pub(super) pivot: Option<Pivot>,
    /// The column a row is counted in (a count or share of rows).
    pub(super) row_offset: usize,
    /// The measured columns, each once, in the order first measured, with what they keep.
    pub(super) measured: Vec<(usize, Keeps)>,
    /// The columns whose types the first pass counts, in order.
    pub(super) typed: Vec<usize>,
    /// Each typed column's type, once known.
    pub(super) types: Vec<(usize, &'static str)>,
    pub(super) date1904: bool,
    /// What text the caller opts in to reading as numbers or dates (`number_as_text`,
    /// `date_as_text`).
    pub(super) coerce: Vec<&'static str>,
    /// The values read without their quotes ([`Plan::settle`]).
    pub(super) unquoted: Vec<(String, Option<String>, String)>,
    /// Derived from a dataset: whether its type labels are a derive's (`None`: a table).
    pub(super) dataset: Option<bool>,
}

/// A measure as the tool's call gives it: its function, column and name.
pub(super) type MeasureArgs<'a> = (&'static str, Option<&'a str>, Option<&'a str>);

/// The arguments a plan is made of, as the tool's call gives them.
pub(super) struct Arguments<'a> {
    pub(super) id: &'a str,
    pub(super) where_: &'a [Map<String, Value>],
    pub(super) group_by: Option<&'a [String]>,
    pub(super) measures: Option<Vec<MeasureArgs<'a>>>,
    pub(super) bins: Option<BinsArgs<'a>>,
    /// `pivot` and `pivot_values`.
    pub(super) pivot: (Option<&'a str>, Option<&'a [String]>),
    pub(super) coerce: Vec<&'static str>,
}

impl Plan {
    /// The plan of `given` over `columns` (0.1's `_Plan.__init__`):
    /// a table's, or a dataset's (`dataset`: whether its labels are a derive's), its dates
    /// from 1904 or not.
    ///
    /// # Errors
    /// An id of the wrong shape; a filter, group, measure, bins or pivot refused; a column
    /// there is not; output columns of the same name.
    pub(super) fn new(
        columns: &dyn Columns,
        given: &Arguments<'_>,
        (date1904, dataset): (bool, Option<bool>),
    ) -> Result<Plan, Stop> {
        if !ooxml_sheets::address::is_dataset_id(given.id) {
            return Err(DeriveError::new(
                "bad_source",
                "id names a dataset, as a table name is written (by_category)",
                "id",
            )
            .into());
        }
        let tests = tests(columns, given.where_)?;
        let mut group = Vec::new();
        for name in given.group_by.unwrap_or_default() {
            let offset = columns.index(name)?;
            let spelled = columns.names().get(offset).cloned().unwrap_or_default();
            group.push((spelled, offset));
        }
        let mut folded: Vec<String> = group.iter().map(|(g, _)| fold(g)).collect();
        folded.sort();
        folded.dedup();
        if folded.len() != group.len() {
            return Err(DeriveError::new("bad_group", "group_by names each column once", "group_by").into());
        }
        let measures = measures(columns, given.measures.as_deref())?;
        let bins = given.bins.map(|b| Bins::new(columns, b, &group)).transpose()?;
        let pivot = Pivot::new(columns, given.pivot, &group, bins.as_ref())?;
        // a pivot's measures name no column of their own: its values' columns do
        let names = group
            .iter()
            .map(|(g, _)| g.as_str())
            .chain(bins.iter().map(|b| b.name.as_str()))
            .chain(measures.iter().filter(|_| pivot.is_none()).map(|m| m.name.as_str()));
        if !distinct(names) {
            return Err(DeriveError::new(
                "duplicate_name",
                "every output column needs its own name: give the measures (or bins) another as",
                "measures",
            )
            .into());
        }
        if pivot.is_some() && !distinct(measures.iter().map(|m| m.name.as_str())) {
            return Err(DeriveError::new("duplicate_name", "every measure needs its own as", "measures").into());
        }
        let row_offset = group
            .first()
            .map(|(_, o)| *o)
            .or(bins.as_ref().map(|b| b.offset))
            .or(pivot.as_ref().map(|p| p.offset))
            .unwrap_or(0);
        let measured = measured(&measures);
        let mut typed: Vec<usize> = tests
            .iter()
            .map(|t| t.offset)
            .chain(measured.iter().map(|(o, _)| *o))
            .chain(group.iter().map(|(_, o)| *o))
            .chain(bins.iter().map(|b| b.offset))
            .chain(pivot.iter().map(|p| p.offset))
            .collect();
        typed.sort_unstable();
        typed.dedup();
        Ok(Plan {
            tests,
            group,
            measures,
            bins,
            pivot,
            row_offset,
            measured,
            typed,
            types: Vec::new(),
            date1904,
            coerce: given.coerce.clone(),
            unquoted: Vec::new(),
            dataset,
        })
    }

    /// Reads the values of filters and `pivot_values` written in quotes without them, where
    /// only so the column (of `rows`, of `types`) holds them: one more pass over the columns
    /// of such values, none without one.
    ///
    /// # Errors
    /// A part that cannot be read.
    pub(super) fn settle(&mut self, rows: &dyn Rows, types: &[(usize, &'static str)]) -> Result<(), ToolError> {
        let text = |offset: usize| {
            let t = types.iter().find(|(o, _)| *o == offset).map(|(_, t)| *t);
            matches!(t, Some("text" | "list"))
        };
        let value = |position, offset| rows.value(position, offset).map(|v| v.json);
        let (count, date1904) = (rows.count(), self.date1904);
        let mut quoted = Quoted::of(&self.tests);
        quoted.retain(|q| text(q.offset()));
        settle(&mut quoted, count, date1904, value)?;
        self.unquoted = Quoted::read(quoted, &mut self.tests);
        if let Some(pivot) = self.pivot.as_mut().filter(|p| text(p.offset)) {
            let mut quoted = pivot.quoted();
            settle(&mut quoted, count, date1904, value)?;
            pivot.read(&quoted);
            self.unquoted.extend(Quoted::read(quoted, &mut []));
        }
        Ok(())
    }

    /// The type of the column at `offset` (`blank` before the types are known).
    pub(super) fn type_of(&self, offset: usize) -> &'static str {
        self.types
            .iter()
            .find(|(o, _)| *o == offset)
            .map_or("blank", |(_, t)| *t)
    }

    /// The columns the second pass reads: the typed ones and the one a row is counted in.
    pub(super) fn read(&self) -> Vec<usize> {
        let mut read = self.typed.clone();
        if !read.contains(&self.row_offset) {
            read.push(self.row_offset);
            read.sort_unstable();
        }
        read
    }

    /// Refuses what the columns' types do not take, before anything is computed (0.1's
    /// `check_types`); `issues`: per column, its text cells that read as another type.
    ///
    /// # Errors
    /// A filter, group or pivot column, listed pivot value, measure or bins its column's type
    /// does not take.
    pub(super) fn check_types(
        &mut self,
        names: &[String],
        types: Vec<(usize, &'static str)>,
        issues: &[(usize, Vec<(&'static str, Count)>)],
    ) -> Result<(), DeriveError> {
        self.types = types;
        let name_of = |o: usize| names.get(o).cloned().unwrap_or_default();
        for test in &self.tests {
            test.check(self.type_of(test.offset), self.date1904)?;
        }
        let pivot = self.pivot.as_ref().map(|p| (&p.column, &p.offset, "pivot"));
        for (column, offset, field) in self.group.iter().map(|(c, o)| (c, o, "group_by")).chain(pivot) {
            if self.type_of(*offset) == "list" {
                let options: Vec<String> = self
                    .types
                    .iter()
                    .filter(|(_, t)| !matches!(*t, "list" | "blank"))
                    .map(|(o, _)| name_of(*o))
                    .take(50)
                    .collect();
                return Err(DeriveError::new(
                    "wrong_type",
                    format!(
                        "{column} holds lists (its declaration splits its text) and is not grouped by: count it, or filter it with eq, in or contains"
                    ),
                    field,
                )
                .column(column, Some("list"))
                .options(options));
            }
        }
        if let Some(pivot) = &mut self.pivot {
            let t = self
                .types
                .iter()
                .find(|(o, _)| *o == pivot.offset)
                .map_or("blank", |(_, t)| *t);
            pivot.check(t, self.date1904)?;
        }
        for m in &self.measures {
            let (Some(offset), Some(column)) = (m.offset, m.column.as_deref()) else {
                continue;
            };
            let t = self.type_of(offset);
            let allowed = types_of(m.function);
            if allowed.contains(&t) {
                continue;
            }
            let takes: Vec<&str> = FUNCTIONS.iter().copied().filter(|f| types_of(f).contains(&t)).collect();
            let reason = if t == "blank" {
                "holds no values".to_owned()
            } else if t == "list" {
                "holds lists (its declaration splits its text): count counts its cells; filter it with eq, in or contains"
                    .to_owned()
            } else if t == "text" && matches!(m.function, "min" | "max") {
                "has no measured order (text collation is not measured)".to_owned()
            } else {
                format!("is not what {} takes ({})", m.function, allowed.join(", "))
            };
            let found = issues.iter().find(|(o, _)| *o == offset).map(|(_, f)| f.as_slice());
            let (hint, issue) = self.stored_as_text(m.function, t, found.unwrap_or_default(), column);
            return Err(DeriveError::new(
                "wrong_type",
                format!(
                    "{column} is a {t} column and {reason}; it takes {}{hint}",
                    takes.join(", ")
                ),
                "measures",
            )
            .column(column, Some(t))
            .options(takes)
            .issue(issue));
        }
        let (t, date1904) = match &self.bins {
            Some(b) => (self.type_of(b.offset), self.date1904),
            None => return Ok(()),
        };
        if let Some(bins) = &mut self.bins {
            bins.check(t, date1904)?;
        }
        Ok(())
    }
}

impl Plan {
    /// What a refusal of `function` on a `t` column adds when the column's text holds dates
    /// or numbers (0.1's `_stored_as_text`): the words, and the issue with its cells; a
    /// caller's dataset's ISO dates may be labelled instead, and the words say how; a
    /// `coerce` that read none of the column's values says so.
    fn stored_as_text(
        &self,
        function: &str,
        t: &str,
        found: &[(&'static str, Count)],
        column: &str,
    ) -> (String, Option<(&'static str, Count)>) {
        if t != "text" {
            return (String::new(), None);
        }
        let takes = |issue: &str| {
            let wants: &[&str] = if matches!(issue, "number_as_text" | LOCALE_NUMBER) {
                &["number"]
            } else {
                &MOMENTS
            };
            types_of(function).iter().any(|t| wants.contains(t))
        };
        // with coerce asked, what it does not read says more than what it reads
        let numbers = if self.coerce.contains(&"number_as_text") {
            [LOCALE_NUMBER, "number_as_text"]
        } else {
            ["number_as_text", LOCALE_NUMBER]
        };
        for issue in ["date_as_text", "local_date_text"].into_iter().chain(numbers) {
            let Some((_, cells)) = found.iter().find(|(i, _)| *i == issue) else {
                continue;
            };
            if !takes(issue) {
                continue;
            }
            let first = cells.first.first().cloned().unwrap_or_default();
            if issue == LOCALE_NUMBER {
                let words = format!(
                    ". {} of its values may be numbers stored as text ({issue}, first {first}) that read differently by locale (1.234 is 1234 with a decimal comma), and the dataset does not know, or no longer knows once it was saved and loaded, the number format of the workbook they came from, so coerce does not read them: derive the dataset again from the workbook's table (t:), or give the values as numbers",
                    cells.count
                );
                return (words, Some((issue, cells.clone())));
            }
            let what = if issue == "number_as_text" { "numbers" } else { "dates" };
            let mut words = format!(
                ". {} of its values are {what} stored as text ({issue}, first {first})",
                cells.count
            );
            let coerced = self.coerce.contains(&issue);
            if issue == "local_date_text" {
                words.push_str("; they are read as dates only when the workbook is opened with local_dates");
            } else if coerced {
                words.push_str(&format!(", too few to make it a {} column", &what[..what.len() - 1]));
            } else {
                words.push_str(&format!(": coerce [\"{issue}\"] reads them as {what}"));
            }
            if self.dataset == Some(false) && issue == "date_as_text" && !coerced {
                words.push_str(&format!(
                    ", as labelling the dataset's column does (Dataset.from_records(..., types={{{}: \"date\"}}))",
                    repr_str(column)
                ));
            }
            return (words, Some((issue, cells.clone())));
        }
        for (issue, what) in [("date_as_text", "a date"), ("number_as_text", "a number")] {
            if self.coerce.contains(&issue) && takes(issue) {
                return (
                    format!(". coerce [\"{issue}\"] did not apply: none of its values reads as {what}"),
                    None,
                );
            }
        }
        (String::new(), None)
    }
}

/// The measured columns, each once, in the order first measured, with what they keep.
fn measured(measures: &[Measure]) -> Vec<(usize, Keeps)> {
    let mut measured: Vec<(usize, Keeps)> = Vec::new();
    for m in measures {
        let Some(offset) = m.offset else { continue };
        let at = match measured.iter().position(|(o, _)| *o == offset) {
            Some(at) => at,
            None => {
                measured.push((offset, Keeps::default()));
                measured.len() - 1
            }
        };
        if let Some((_, keeps)) = measured.get_mut(at) {
            match m.function {
                "sum" | "mean" | "share" => keeps.sum = true,
                "min" | "max" => keeps.extremes = true,
                "first" | "last" => keeps.ends = true,
                "median" => keeps.median = true,
                "distinct" => keeps.distinct = true,
                _ => {}
            }
        }
    }
    measured
}

/// Whether no two of `names` are the same, case aside.
fn distinct<'n>(names: impl Iterator<Item = &'n str>) -> bool {
    let mut folded: Vec<String> = names.map(fold).collect();
    let all = folded.len();
    folded.sort();
    folded.dedup();
    folded.len() == all
}

/// A name as compared case aside.
pub(super) fn fold(name: &str) -> String {
    ooxml_base::pystr::casefold(name)
}

/// The tests of `where_` (0.1's `_tests`, list form), each column found.
fn tests(columns: &dyn Columns, where_: &[Map<String, Value>]) -> Result<Vec<Test>, Stop> {
    let mut out = Vec::with_capacity(where_.len());
    for item in where_ {
        let column = item.get("column").and_then(Value::as_str).unwrap_or_default();
        let offset = columns.index(column)?;
        let name = columns.names().get(offset).cloned().unwrap_or_default();
        out.push(test_of(&Given {
            name,
            offset,
            op: item.get("op").and_then(Value::as_str).unwrap_or_default(),
            value: item.get("value"),
            values: item.get("values").and_then(Value::as_array).map(Vec::as_slice),
            loose: item.get("loose").and_then(Value::as_bool).unwrap_or(false),
        })?);
    }
    Ok(out)
}

/// The measures of `given` (0.1's `_measures`): by default a count of rows.
fn measures(columns: &dyn Columns, given: Option<&[MeasureArgs<'_>]>) -> Result<Vec<Measure>, Stop> {
    let default = [("count", None, None)];
    let given = given.unwrap_or(&default);
    if given.is_empty() || given.len() > MAX_MEASURES {
        return Err(DeriveError::new(
            "bad_measure",
            format!("measures takes 1 to {MAX_MEASURES} measures"),
            "measures",
        )
        .into());
    }
    let mut out = Vec::with_capacity(given.len());
    for (function, column, name) in given {
        let (column, offset) = match column {
            None => {
                if !ROW_FUNCTIONS.contains(function) {
                    return Err(DeriveError::new(
                        "bad_measure",
                        format!("{function} needs a column; only count and share count rows without one"),
                        "measures",
                    )
                    .into());
                }
                (None, None)
            }
            Some(column) => {
                let offset = columns.index(column)?;
                (columns.names().get(offset).cloned(), Some(offset))
            }
        };
        let name = match name {
            Some(name) => (*name).to_owned(),
            None => match &column {
                None => (*function).to_owned(),
                Some(column) => format!("{function} {column}"),
            },
        };
        if name.trim_matches(super::super::query::filter::is_space).is_empty() {
            return Err(DeriveError::new("bad_measure", "a measure's as is a name for its column", "measures").into());
        }
        out.push(Measure {
            function,
            column,
            offset,
            name,
        });
    }
    Ok(out)
}

/// The decimals per measure (by name) `round` asks for, of the measures in `numeric` (0.1's
/// `_digits`, a whole number of decimals).
///
/// # Errors
/// Past [`MAX_DIGITS`] either way.
pub(super) fn digits(round: Option<i64>, numeric: &[String]) -> Result<Vec<(String, i32)>, DeriveError> {
    let Some(n) = round else { return Ok(Vec::new()) };
    if n.abs() > MAX_DIGITS {
        return Err(DeriveError::new(
            "bad_round",
            format!("round is a whole number of decimals, -{MAX_DIGITS} to {MAX_DIGITS}"),
            "round",
        ));
    }
    let n = i32::try_from(n).unwrap_or(0);
    Ok(numeric.iter().map(|name| (name.clone(), n)).collect())
}

//! Owns: a check's report (xlsx-agent 0.1.43's `ValidationReport`, `DataProblem`,
//! `CheckedTable` and `_Problems`): the problems as they are met, cells next to each other in
//! a column with the same problem kept as one run over a range, in the schema's order (the
//! sheets, then each table's own problems, then its cells by row and column), at most
//! [`MAX_PROBLEMS`] runs kept and the cells past them counted; every problem cell counted by
//! code; each problem as the reply gives it, with its line for a person fixing the file.
//!
//! Must not: hold a cell's content: problems carry addresses, names, codes, types and counts.

use ooxml_base::pyfmt::repr_float;
use ooxml_sheets::column_letters;
use serde_json::{Map, Value};
use std::collections::HashMap;

/// Every problem code, in the order a report lists a table's problems.
pub(super) const CODES: [&str; 14] = [
    "missing_sheet",
    "missing_table",
    "missing_column",
    "no_validation_list",
    "no_cached_value",
    "required_blank",
    "wrong_type",
    "out_of_range",
    "off_step",
    "not_in_enum",
    "not_in_list",
    "pattern_mismatch",
    "duplicate_key",
    "duplicate_value",
];

/// A formula's cache statuses, in the order the report counts them.
const CACHE_STATUSES: [&str; 3] = ["cached_unverified", "invalidated", "absent"];

/// The most problems a report keeps; past it, cells are only counted.
pub(super) const MAX_PROBLEMS: usize = 10_000;

/// What a problem says besides its code and place, in order (never a cell's content).
pub(super) type Details = Vec<(&'static str, Value)>;

/// One problem: its code, where (a cell, a run of cells in one column, a table, or a sheet
/// as `Stock!`), how many cells, the table and column, and what was expected.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Problem {
    pub(super) code: &'static str,
    pub(super) at: String,
    pub(super) cells: usize,
    pub(super) table: Option<String>,
    pub(super) column: Option<String>,
    pub(super) details: Details,
}

impl Problem {
    /// As the reply gives it (0.1's `DataProblem.as_dict`).
    pub(super) fn json(&self) -> Value {
        let mut out = Map::new();
        out.insert("code".into(), Value::from(self.code));
        out.insert("at".into(), Value::from(self.at.as_str()));
        if self.cells != 1 {
            out.insert("cells".into(), Value::from(self.cells));
        }
        if let Some(table) = &self.table {
            out.insert("table".into(), Value::from(table.as_str()));
        }
        if let Some(column) = &self.column {
            out.insert("column".into(), Value::from(column.as_str()));
        }
        for (key, value) in &self.details {
            out.insert((*key).into(), value.clone());
        }
        out.insert("message".into(), Value::from(self.message()));
        Value::Object(out)
    }

    fn detail(&self, key: &str) -> Option<&Value> {
        self.details.iter().find(|(k, _)| *k == key).map(|(_, v)| v)
    }

    fn text(&self, key: &str) -> String {
        match self.detail(key) {
            Some(Value::String(text)) => text.clone(),
            Some(Value::Number(n)) => number_text(n),
            Some(other) => other.to_string(),
            None => String::new(),
        }
    }

    /// The problem in a line, for a person fixing the file: addresses, names, codes and
    /// counts only.
    pub(super) fn message(&self) -> String {
        let mut place = self.at.clone();
        if let Some(column) = &self.column {
            if !matches!(self.code, "missing_column" | "no_validation_list") {
                place.push_str(&format!(" ({column})"));
            }
        }
        if self.cells > 1 {
            place.push_str(&format!(", {} cells", self.cells));
        }
        format!("{place}: {}", self.said())
    }

    fn said(&self) -> String {
        let column = self.column.as_deref().unwrap_or_default();
        match self.code {
            "missing_sheet" => format!("no such sheet{}", self.nearest()),
            "missing_table" => {
                let reason = self
                    .detail("reason")
                    .map_or_else(|| "not_found".to_owned(), |_| self.text("reason"));
                format!("not found ({reason}){}", self.nearest())
            }
            "missing_column" => format!("no column {column}{}", self.nearest()),
            "no_validation_list" => {
                let reason = self
                    .detail("reason")
                    .map_or_else(|| "none".to_owned(), |_| self.text("reason"));
                format!("column {column} has no readable data-validation list ({reason})")
            }
            "no_cached_value" => "a formula without a cached value: its value is unknown".to_owned(),
            "required_blank" => "blank; a value is required".to_owned(),
            "wrong_type" => {
                let issue = self
                    .detail("issue")
                    .map(|_| format!(", {}", self.text("issue")))
                    .unwrap_or_default();
                format!("not {} (found {}{issue})", self.text("expected"), self.text("found"))
            }
            "out_of_range" => match (self.detail("min").is_some(), self.detail("max").is_some()) {
                (true, true) => format!("outside {} to {}", self.text("min"), self.text("max")),
                (true, false) => format!("less than {}", self.text("min")),
                _ => format!("more than {}", self.text("max")),
            },
            "off_step" => format!(
                "not {} plus a whole number of steps of {}",
                self.text("base"),
                self.text("step")
            ),
            "not_in_enum" => self.not_among(&format!("{} allowed values", self.text("enum_size"))),
            "not_in_list" => self.not_among(&format!(
                "{} values of the data-validation list",
                self.text("list_size")
            )),
            "pattern_mismatch" => "does not match the pattern".to_owned(),
            "duplicate_key" => format!("the key repeats that of the row at {}", self.text("first")),
            _ => format!("repeats the value at {}", self.text("first")),
        }
    }

    fn not_among(&self, what: &str) -> String {
        let case = if self.text("case") == "ignore" {
            "case ignored"
        } else {
            "case counts"
        };
        let mut text = format!("not one of the {what} ({case})");
        match self.detail("hint").and_then(Value::as_str) {
            Some("case_differs") => text.push_str("; one matches but for case"),
            Some("space_differs") => text.push_str("; one matches but for space at the ends"),
            _ => {}
        }
        text
    }

    fn nearest(&self) -> String {
        match self.detail("nearest").and_then(Value::as_array) {
            Some(names) if !names.is_empty() => {
                let names: Vec<&str> = names.iter().filter_map(Value::as_str).collect();
                format!("; nearest: {}", names.join(", "))
            }
            _ => String::new(),
        }
    }
}

/// A number as Python's `str` writes the int or float 0.1's report holds.
fn number_text(n: &serde_json::Number) -> String {
    match n.as_f64() {
        Some(f) if !(n.is_i64() || n.is_u64()) => repr_float(f),
        _ => n.to_string(),
    }
}

/// A decimal as 0.1's report holds it (`_number`): a whole one as an int, else a float.
pub(super) fn number(value: f64) -> Value {
    if value.fract() == 0.0 && value.abs() < 9.0e18 {
        #[allow(clippy::cast_possible_truncation)]
        return Value::from(value as i64);
    }
    Value::from(value)
}

/// A table or region the schema named and the check found: its address, where it lies, its
/// data rows, how many columns it checked.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct CheckedTable {
    pub(super) table: String,
    pub(super) range: String,
    pub(super) rows: usize,
    pub(super) columns: usize,
}

impl CheckedTable {
    pub(super) fn json(&self) -> Value {
        serde_json::json!({"table": self.table, "range": self.range, "rows": self.rows, "columns": self.columns})
    }
}

/// What a check found: the problems in order, every problem cell by code, the tables
/// checked, the problem cells past [`MAX_PROBLEMS`] runs, the formula cells checked by cache
/// status (and `external`).
#[derive(Debug, Clone, Default)]
pub(super) struct Report {
    pub(super) problems: Vec<Problem>,
    pub(super) counts: Vec<(&'static str, usize)>,
    pub(super) tables: Vec<CheckedTable>,
    pub(super) cut: usize,
    pub(super) cache: Vec<(&'static str, usize)>,
}

impl Report {
    /// No problem at all.
    pub(super) fn ok(&self) -> bool {
        self.counts.is_empty()
    }
}

/// Where a problem sorts: the table (-1 for the sheets), the phase (0 a table's own
/// problems, 1 its cells), the row and column offset, the code.
type Order = (i64, u8, (u32, usize), usize);

/// A cell a problem is at: its address, its sheet as written, its row and column.
pub(super) struct At<'a> {
    pub(super) a: &'a str,
    pub(super) sheet: &'a str,
    pub(super) row: u32,
    pub(super) column: u32,
}

/// A run of cells with one problem, open while the next row may extend it.
#[derive(Debug)]
struct Run {
    order: Order,
    first: String,
    last: u32,
    cells: usize,
    label: String,
    column: String,
}

/// What a run is kept by: the table, the cell's sheet and column, the code and the details.
type RunKey = (usize, String, u32, &'static str, String);

/// The problems as they are met (0.1's `_Problems`).
#[derive(Debug, Default)]
pub(super) struct Problems {
    kept: Vec<(Order, Problem)>,
    open: HashMap<RunKey, (Run, Details)>,
    counts: HashMap<&'static str, usize>,
    cut: usize,
    runs: usize,
    cache: HashMap<&'static str, usize>,
}

fn code_index(code: &str) -> usize {
    CODES.iter().position(|c| *c == code).unwrap_or(CODES.len())
}

fn kept_details(details: Details) -> Details {
    details
        .into_iter()
        .filter(|(_, v)| !v.is_null() && v.as_array().is_none_or(|a| !a.is_empty()))
        .collect()
}

impl Problems {
    /// A problem of no one cell (a sheet's, a table's, a column's), at `address`.
    pub(super) fn add_at(
        &mut self,
        (table, place): (i64, (u32, usize)),
        code: &'static str,
        address: &str,
        (label, column): (Option<&str>, Option<&str>),
        details: Details,
    ) {
        *self.counts.entry(code).or_default() += 1;
        let problem = Problem {
            code,
            at: address.to_owned(),
            cells: 1,
            table: label.map(str::to_owned),
            column: column.map(str::to_owned),
            details: kept_details(details),
        };
        self.kept.push(((table, 0, place, code_index(code)), problem));
    }

    /// A problem of the cell `at`, of table `table` (at `offset` among its columns), joined
    /// to the open run of the same problem in the row above.
    pub(super) fn add_cell(
        &mut self,
        (table, offset): (usize, usize),
        code: &'static str,
        at: &At<'_>,
        (label, column): (&str, &str),
        details: Details,
    ) {
        *self.counts.entry(code).or_default() += 1;
        let details = kept_details(details);
        let key: RunKey = (
            table,
            at.sheet.to_owned(),
            at.column,
            code,
            Value::Array(details.iter().map(|(k, v)| serde_json::json!([k, v])).collect()).to_string(),
        );
        if let Some((run, _)) = self.open.get_mut(&key) {
            if run.last + 1 == at.row {
                run.last = at.row;
                run.cells += 1;
                return;
            }
        }
        if let Some(found) = self.open.remove(&key) {
            self.close(&key, found);
        }
        if self.runs >= MAX_PROBLEMS {
            self.cut += 1;
            return;
        }
        self.runs += 1;
        let order = (
            i64::try_from(table).unwrap_or(i64::MAX),
            1,
            (at.row, offset),
            code_index(code),
        );
        let run = Run {
            order,
            first: at.a.to_owned(),
            last: at.row,
            cells: 1,
            label: label.to_owned(),
            column: column.to_owned(),
        };
        self.open.insert(key, (run, details));
    }

    /// A formula cell checked, by its cache status, and whether it refers to another
    /// workbook.
    pub(super) fn count_cache(&mut self, status: &str, external: bool) {
        if let Some(status) = CACHE_STATUSES.iter().find(|s| **s == status) {
            *self.cache.entry(status).or_default() += 1;
        }
        if external {
            *self.cache.entry("external").or_default() += 1;
        }
    }

    fn close(&mut self, key: &RunKey, (run, details): (Run, Details)) {
        let first_row = run.last + 1 - u32::try_from(run.cells).unwrap_or(1);
        let at = if run.last == first_row {
            run.first
        } else {
            format!(
                "{}:{}{}",
                run.first,
                column_letters(key.2).unwrap_or_default(),
                run.last
            )
        };
        let problem = Problem {
            code: key.3,
            at,
            cells: run.cells,
            table: Some(run.label),
            column: Some(run.column),
            details,
        };
        self.kept.push((run.order, problem));
    }

    /// The report: every open run closed, the problems in order, the counts by code.
    pub(super) fn done(mut self, tables: Vec<CheckedTable>) -> Report {
        let mut open: Vec<(RunKey, (Run, Details))> = self.open.drain().collect();
        open.sort_by_key(|(_, (run, _))| run.order);
        for (key, run) in open {
            self.close(&key, run);
        }
        self.kept.sort_by_key(|(order, _)| *order);
        let counts = CODES
            .iter()
            .filter_map(|code| self.counts.get(code).map(|n| (*code, *n)))
            .collect();
        let cache = CACHE_STATUSES
            .iter()
            .chain(["external"].iter())
            .filter_map(|status| self.cache.get(status).filter(|n| **n > 0).map(|n| (*status, *n)))
            .collect();
        Report {
            problems: self.kept.into_iter().map(|(_, p)| p).collect(),
            counts,
            tables,
            cut: self.cut,
            cache,
        }
    }
}

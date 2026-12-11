//! A schema's types checked in the first pass: for each column it gives a type
//! ([`ColumnRead::as_type`]), the first value that is not one, under each reading of the
//! column, with where; so a refusal comes before anything is written, and names the
//! value. A schema naming a table or a column the export does not have is refused with
//! the ones it has.

use super::infer::{fits, Cell, Value};
use super::readings::{Reading, POSIX_FROM};
use super::schema::{ColumnRead, ReadAs};
use super::tables::Tables;
use crate::{DataError, Location};

/// The names a refusal lists, at most.
const LISTED: usize = 40;

/// One typed column's check.
struct Check {
    table: String,
    column: String,
    want: ReadAs,
    /// The first year of the century of its two-digit years.
    from: i32,
    /// Per reading ([`Reading::of`]): the first value that is not of the type, and where.
    bad: [Option<Box<(Location, String)>>; 4],
    /// Per reading: whether its timestamps have offsets (they all have, or none).
    zoned: [Option<bool>; 4],
}

impl Check {
    fn see(&mut self, cell: &Cell<'_>, at: &dyn Fn() -> Location) {
        for (i, (bad, zoned)) in self.bad.iter_mut().zip(&mut self.zoned).enumerate() {
            if bad.is_some() {
                continue;
            }
            let reading = Reading {
                from: self.from,
                ..Reading::of(i)
            };
            let value = cell.value_in(reading);
            let ok = fits(self.want, value)
                && match (self.want, value) {
                    (ReadAs::EpochSeconds, Value::Int(n)) => n.checked_mul(1_000_000).is_some(),
                    (ReadAs::EpochMillis, Value::Int(n)) => n.checked_mul(1_000).is_some(),
                    (ReadAs::Timestamp, Value::Date(_) | Value::Stamp { .. }) => {
                        let has = matches!(value, Value::Stamp { offset: Some(_), .. });
                        *zoned.get_or_insert(has) == has
                    }
                    _ => true,
                };
            if !ok {
                let text: String = cell.text().chars().take(32).collect();
                *bad = Some(Box::new((at(), text)));
            }
        }
    }
}

/// The checks of a pass's columns that a schema gives a type.
pub(crate) struct Checks<'a> {
    schema: &'a [ColumnRead],
    checks: Vec<Check>,
    /// Per table, per column: its check.
    at: Vec<Vec<Option<usize>>>,
}

impl<'a> Checks<'a> {
    pub(crate) fn new(schema: &'a [ColumnRead]) -> Self {
        Self {
            schema,
            checks: Vec::new(),
            at: Vec::new(),
        }
    }

    /// The schema.
    pub(crate) fn schema(&self) -> &'a [ColumnRead] {
        self.schema
    }

    /// The row `cells` of table `t`, the column `k`'s place given by `at(k)`.
    pub(crate) fn row(&mut self, t: usize, tables: &Tables, cells: &[Cell<'_>], at: &dyn Fn(usize) -> Location) {
        if self.schema.iter().all(|r| r.as_type.is_none()) {
            return;
        }
        if self.at.len() <= t {
            self.at.resize(t + 1, Vec::new());
        }
        let Some((table, at_t)) = tables.list.get(t).zip(self.at.get_mut(t)) else {
            return;
        };
        while at_t.len() < table.columns.names.len() {
            let name = table.columns.names.get(at_t.len()).map_or("", String::as_str);
            let rule = self
                .schema
                .iter()
                .find(|r| r.table_name() == table.name && r.column == name);
            let check = rule.and_then(|r| Some((r, r.as_type?))).map(|(r, want)| {
                self.checks.push(Check {
                    table: table.name.clone(),
                    column: r.column.clone(),
                    want,
                    from: r.two_digit_years_from.unwrap_or(POSIX_FROM),
                    bad: Default::default(),
                    zoned: [None; 4],
                });
                self.checks.len() - 1
            });
            at_t.push(check);
        }
        for (k, cell) in cells.iter().enumerate() {
            if let Some(check) = at_t.get(k).copied().flatten().and_then(|c| self.checks.get_mut(c)) {
                check.see(cell, &|| at(k));
            }
        }
    }

    /// The checks of the guesses' scans added: their tables' columns are named as the
    /// export's will be.
    pub(crate) fn absorb(&mut self, others: impl IntoIterator<Item = Checks<'a>>) {
        for other in others {
            self.checks.extend(other.checks);
        }
        self.at.clear();
    }

    fn find(&self, table: &str, column: &str) -> Option<&Check> {
        self.checks.iter().find(|c| c.table == table && c.column == column)
    }

    /// Per reading, whether every value of the column fits its type (no type: all do).
    pub(crate) fn fits(&self, table: &str, column: &str) -> [bool; 4] {
        self.find(table, column).map_or([true; 4], |c| {
            [0, 1, 2, 3].map(|i| c.bad.get(i).is_some_and(Option::is_none))
        })
    }

    /// The refusal of the column whose values do not all fit its type under `reading`.
    pub(crate) fn refusal(&self, table: &str, column: &str, reading: Reading) -> DataError {
        let Some((check, Some(bad))) = self
            .find(table, column)
            .map(|c| (c, c.bad.get(reading.index()).and_then(Option::as_ref)))
        else {
            return DataError::Invalid(format!("column {column:?} does not fit its schema type"));
        };
        let (at, value) = &**bad;
        let mark = if reading.comma {
            "a decimal comma"
        } else {
            "a decimal point"
        };
        let order = if reading.dmy { "day first" } else { "month first" };
        let want = serde_json::to_value(check.want).ok();
        let want = want.as_ref().and_then(serde_json::Value::as_str).unwrap_or("its type");
        let why = format!(
            "the schema reads column {column:?} as {want}, and {value:?} is not one (read with {mark}, dates \
             {order}): remove the column's as_type to read it as detected, or read it as text"
        );
        DataError::malformed(at.clone(), why)
    }
}

/// A schema naming a table or a column `tables` do not have is refused, with the ones
/// they have.
pub(crate) fn check_schema(schema: &[ColumnRead], tables: &Tables) -> Result<(), DataError> {
    for rule in schema {
        let name = rule.table_name();
        let at = Location {
            table: (name != crate::format::ROOT).then(|| name.to_owned()),
            name: Some(rule.column.clone()),
            ..Location::default()
        };
        let Some(table) = tables.list.iter().find(|t| t.name == name) else {
            let names: Vec<&str> = tables.list.iter().map(|t| t.name.as_str()).collect();
            let why = format!(
                "the schema names table {name:?}, which the export does not have: its tables are {}",
                listed(&names)
            );
            return Err(DataError::malformed(at, why));
        };
        let columns = &table.columns;
        let data = columns
            .names
            .iter()
            .zip(&columns.roles)
            .filter(|(_, role)| role.is_none());
        let names: Vec<&str> = data.map(|(n, _)| n.as_str()).collect();
        if !names.contains(&rule.column.as_str()) {
            let why = format!(
                "the schema names column {:?} of table {name:?}, which it does not have: its columns are {}",
                rule.column,
                listed(&names)
            );
            return Err(DataError::malformed(at, why));
        }
    }
    Ok(())
}

/// Names as a refusal lists them: the first [`LISTED`], and how many more.
fn listed(names: &[&str]) -> String {
    let shown: Vec<String> = names.iter().take(LISTED).map(|n| format!("{n:?}")).collect();
    match names.len().saturating_sub(LISTED) {
        0 => shown.join(", "),
        more => format!("{} and {more} more", shown.join(", ")),
    }
}

//! A schema's types checked in the first pass: for each column it gives a type
//! ([`ColumnRead::as_type`]), the values that are not one, under each reading of the
//! column: how many, and the first few distinct ones with their records; so a refusal comes
//! before anything is written, and names the values (which `blank_values` can name in
//! turn). A schema naming a table or a column the export does not have is refused with
//! the ones it has.

use super::infer::{fits, Cell, Value};
use super::readings::{Reading, POSIX_FROM};
use super::schema::{ColumnRead, ReadAs};
use super::tables::Tables;
use crate::{DataError, Location};

/// The names a refusal lists, at most.
const LISTED: usize = 40;
/// The distinct values that are not of the type a refusal lists, at most.
const UNFIT_LISTED: usize = 5;

/// The values of a column that are not of its type, under one reading.
#[derive(Default)]
struct Bad {
    /// The first one's place.
    first: Option<Box<Location>>,
    /// The first distinct ones, each with its first record.
    values: Vec<(u64, String)>,
    count: u64,
}

/// One typed column's check.
struct Check {
    table: String,
    column: String,
    want: ReadAs,
    /// The first year of the century of its two-digit years.
    from: i32,
    /// Per reading ([`Reading::of`]): the values that are not of the type.
    bad: [Bad; 4],
    /// Per reading: whether its timestamps have offsets (they all have, or none).
    zoned: [Option<bool>; 4],
}

impl Check {
    fn see(&mut self, cell: &Cell<'_>, at: &dyn Fn() -> Location) {
        for (i, (bad, zoned)) in self.bad.iter_mut().zip(&mut self.zoned).enumerate() {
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
                bad.count += 1;
                let text: String = cell.text().chars().take(32).collect();
                if bad.values.len() < UNFIT_LISTED && bad.values.iter().all(|(_, v)| *v != text) {
                    let place = at();
                    bad.values.push((place.record.unwrap_or(0), text));
                    bad.first.get_or_insert_with(|| Box::new(place));
                }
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
            [0, 1, 2, 3].map(|i| c.bad.get(i).is_some_and(|b| b.count == 0))
        })
    }

    /// The refusal of the column whose values do not all fit its type under `reading`: the
    /// values, with their records, and the ways out.
    pub(crate) fn refusal(&self, table: &str, column: &str, reading: Reading) -> DataError {
        let Some((check, bad)) = self
            .find(table, column)
            .and_then(|c| Some((c, c.bad.get(reading.index())?)))
            .filter(|(_, bad)| bad.count > 0)
        else {
            return DataError::Invalid(format!("column {column:?} does not fit its schema type"));
        };
        let want = serde_json::to_value(check.want).ok();
        let want = want
            .as_ref()
            .and_then(serde_json::Value::as_str)
            .unwrap_or("its type")
            .to_owned();
        // A way of the reading is named only where it changed what fits.
        let differs = |flip: fn(Reading) -> Reading| {
            let other = flip(reading).index();
            check
                .bad
                .get(other)
                .is_none_or(|b| b.count != bad.count || b.values != bad.values)
        };
        let mut ways = Vec::new();
        if differs(|r| Reading { comma: !r.comma, ..r }) {
            ways.push(if reading.comma {
                "with a decimal comma"
            } else {
                "with a decimal point"
            });
        }
        if differs(|r| Reading { dmy: !r.dmy, ..r }) {
            ways.push(if reading.dmy {
                "dates day first"
            } else {
                "dates month first"
            });
        }
        let read = if ways.is_empty() {
            String::new()
        } else {
            format!(" (read {})", ways.join(", "))
        };
        let listed: Vec<String> = bad.values.iter().map(|(r, v)| format!("{v:?} (record {r})")).collect();
        let more = if bad.count > bad.values.len() as u64 {
            format!(", {} values in all", bad.count)
        } else {
            String::new()
        };
        let why = format!(
            "column {column:?} is read as {want}, and these values are not one{read}: {}{more}. Name them in \
             blank_values to read them as blanks, or read the column without as (or as text)",
            listed.join(", ")
        );
        DataError::NotOfType {
            at: bad.first.clone().unwrap_or_default(),
            unfit: Box::new(crate::Unfit {
                table: (table != crate::format::ROOT).then(|| table.to_owned()),
                column: column.to_owned(),
                values: bad.values.iter().map(|(_, v)| v.clone()).collect(),
            }),
            why,
        }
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

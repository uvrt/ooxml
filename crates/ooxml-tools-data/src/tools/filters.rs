//! Owns: a call's filters as the engine takes them, each with its place in the call: a text
//! written in quotes read without them where only so its column holds it
//! ([`Given::settle`]), and what is said where they find no rows ([`Given::told`]). A value
//! without quotes and a call that finds rows cost no scan here.
//!
//! Must not: word a warning (`ooxml_tools::filters` does).

use super::query::condition;
use super::Call;
use crate::args::DataWhere;
use crate::reply::cell;
use crate::session::Opened;
use ooxml_data::query::{holds, some_values, Cell, Condition, Op, Values};
use ooxml_tools::filters::{unquoted, Filters, Has, Sample, Unmatched};
use ooxml_tools::ToolError;
use serde_json::{Map, Value};

/// A table the filters are of, by its export and name.
pub(super) type Of<'t> = (&'t Opened, &'t str);

/// One filter as the call gives it.
#[derive(Debug)]
pub(super) struct Filter {
    pub(super) condition: Condition,
    /// Its place in the call, as a JSON pointer (`/where/0`).
    place: String,
    /// Which of the call's tables its column is of (a join's right: 1), and the column as
    /// that table names it.
    pub(super) side: usize,
    pub(super) column: String,
}

/// The filters of a table, or of a join's rows or its right side.
#[derive(Debug, Default)]
pub(super) struct Given(pub(super) Vec<Filter>);

impl Given {
    /// The filters `given` in the argument `field`.
    pub(super) fn of(field: &str, given: Option<&Vec<DataWhere>>, notes: &mut Vec<String>) -> Self {
        let filters = given.into_iter().flatten().enumerate().map(|(i, w)| {
            let condition = condition(w, notes);
            Filter {
                column: condition.column.clone(),
                condition,
                place: format!("/{field}/{i}"),
                side: 0,
            }
        });
        Self(filters.collect())
    }

    pub(super) fn conditions(&self) -> Vec<Condition> {
        self.0.iter().map(|f| f.condition.clone()).collect()
    }

    /// Reads each quoted value without its quotes where no row of its table meets it as
    /// written and one does without, whatever the other filters find; said in `told`. What
    /// the engine refuses is left for the query to refuse.
    pub(super) fn settle(&mut self, call: &Call<'_>, tables: &[Of<'_>], told: &mut Filters) {
        for filter in &mut self.0 {
            let Some((opened, table)) = tables.get(filter.side) else {
                continue;
            };
            let Filter {
                condition,
                place,
                column,
                ..
            } = filter;
            let one = match condition.op {
                Op::Eq | Op::In | Op::Ne | Op::NotIn => Op::Eq,
                Op::Contains | Op::ContainsAny | Op::NotContains => Op::Contains,
                _ => continue,
            };
            // (a condition's values: `value`, where given, then `values`)
            let mut steps = place.split('/').skip(1);
            let item = steps.next().zip(steps.next()).and_then(|(field, i)| {
                let items = call.arguments.get(field)?;
                items.get(i.parse::<usize>().ok()?)
            });
            let value_given = item.is_some_and(|w| w.get("value").is_some_and(|v| !v.is_null()));
            for (i, value) in condition.values.iter_mut().enumerate() {
                let Some(inner) = unquoted(value).map(str::to_owned) else {
                    continue;
                };
                let any = |text: &str| {
                    let mut alone = Condition::new(column, one, &[text]);
                    alone.loose = condition.loose;
                    holds(&opened.store, table, &alone, call.scan())
                };
                if matches!(any(value), Ok(false)) && matches!(any(&inner), Ok(true)) {
                    let at = match (value_given, i) {
                        (true, 0) => format!("{place}/value"),
                        (true, i) => format!("{place}/values/{}", i - 1),
                        (false, i) => format!("{place}/values/{i}"),
                    };
                    told.unquoted.push((at, Some(condition.column.clone()), inner.clone()));
                    *value = inner;
                }
            }
        }
    }

    /// Adds to `told` the filters no row of its table meets alone, with some values of each
    /// one's column. `only`: the call found no row by these filters alone, so a single one
    /// needs no scan to tell.
    ///
    /// # Errors
    /// The store cannot be read; cancelled.
    pub(super) fn unmatched(
        &self,
        call: &Call<'_>,
        tables: &[Of<'_>],
        (only, told): (bool, &mut Filters),
    ) -> Result<(), ToolError> {
        for filter in &self.0 {
            let Some((opened, table)) = tables.get(filter.side) else {
                continue;
            };
            let failed = |e| call.query_error(&opened.export, e);
            let Filter {
                condition,
                place,
                column,
                ..
            } = filter;
            let known = only && self.0.len() == 1;
            let alone = Condition {
                column: column.clone(),
                ..condition.clone()
            };
            if !known && holds(&opened.store, table, &alone, call.scan()).map_err(failed)? {
                continue;
            }
            let (mut sample, mut any) = (Sample::default(), false);
            let (kind, values) = some_values(&opened.store, table, column, call.scan(), &mut |c| {
                any = true;
                sample.add(&c.text());
                !sample.full()
            })
            .map_err(failed)?;
            let shown = |c: &Cell| cell(c, usize::MAX, &mut 0);
            let has = match values {
                Values::Range(least, greatest) => Some(Has::Range(shown(&least), shown(&greatest))),
                Values::First { all } => any.then(|| {
                    sample.some |= !all;
                    Has::Texts(sample)
                }),
            };
            told.unmatched.push(Unmatched {
                at: place.clone(),
                column: condition.column.clone(),
                op: condition.op.name().to_owned(),
                kind: kind.label().to_owned(),
                has,
            });
        }
        Ok(())
    }
}

/// A call's `where` over one table, its quoted values settled ([`Given::settle`]), and what is
/// said of them so far.
pub(super) fn settled(
    given: Option<&Vec<DataWhere>>,
    call: &Call<'_>,
    of: Of<'_>,
    notes: &mut Vec<String>,
) -> (Given, Filters) {
    let (mut given, mut told) = (Given::of("where", given, notes), Filters::default());
    given.settle(call, &[of], &mut told);
    (given, told)
}

/// The one table's filters of a call that found `matched` rows, said in `data` and `notes`:
/// where it found none of a table's rows, those that find none.
///
/// # Errors
/// As [`Given::unmatched`]'s.
pub(super) fn tell(
    given: &Given,
    call: &Call<'_>,
    (opened, table, rows): (&Opened, &str, u64),
    (matched, mut told): (u64, Filters),
    (data, notes): (&mut Map<String, Value>, &mut Vec<String>),
) -> Result<Filters, ToolError> {
    if matched == 0 && rows > 0 {
        given.unmatched(call, &[(opened, table)], (true, &mut told))?;
        if told.unmatched.is_empty() && !given.0.is_empty() {
            told.together = Some(ooxml_tools::filters::NONE_MEETS_ALL);
        }
    }
    told.report(data, notes);
    Ok(told)
}

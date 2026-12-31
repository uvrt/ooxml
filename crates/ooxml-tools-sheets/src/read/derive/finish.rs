//! Owns: a derive's result from what its passes kept (xlsx-agent 0.1.43's `derive._finish`,
//! `_value`, `_output_type`, `_sorted`, `_not_output`, `_round` and `_cache`): one row per
//! group in the order first met (one row without `group_by`), each measure's value computed
//! exactly from its cells' stored doubles and rounded once (`ooxml_sheets::exact`), each
//! value's sources; with a pivot, each measure a column per pivot value; sorted, cut to `top`, rounded half away from zero for the reported rows
//! (the unrounded kept); and what was left out, coerced, cleaned, hidden and read from
//! formula caches.
//!
//! Must not: read a cell, or keep the result (the handler defines the dataset).

use super::super::query::watch::unmatched;
use super::super::query::Count;
use super::pass::{text_key, typed_key, Acc, Cell, Group, GroupKey, Part, SortKey, State, MAX_GROUPS};
use super::pivot::{Pivot, PivotColumn, PivotKey};
use super::plan::{fold, DeriveError, Measure, Plan, MOMENTS, NUMBERS, REASONS};
use super::sources::{Runs, Sourcing};
use super::stages::Staged;
use crate::args::DeriveSort;
use ooxml_base::pyfmt::repr_str;
use ooxml_sheets::book::FormatKind;
use ooxml_sheets::cells::{serial_text, ReadSettings};
use ooxml_sheets::exact::{round_half_away, Ratio};
use ooxml_sheets::source::Uncalculated;
use ooxml_tools::datasets::{Cache, CACHE_EXTERNAL, CACHE_STATUSES};
use ooxml_tools::filters::Filters;
use serde_json::Value;
use std::cmp::Ordering;

/// The most result rows after `top`.
pub(super) const MAX_ROWS: usize = 1_000;
/// The most values in a result (rows times columns).
const MAX_CELLS: usize = 50_000;
const MS_PER_DAY: i64 = 86_400_000;

/// A total a `share` is a fraction of: its value, cells and count.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Total {
    pub(super) value: Value,
    pub(super) sources: Vec<String>,
    pub(super) count: usize,
}

/// A pivot's output column (0.1's `pivot_columns` item): its measure, and the pivot value
/// (`v`, `t`).
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Pivoted {
    pub(super) measure: String,
    pub(super) v: Value,
    pub(super) t: &'static str,
}

/// A pivot value present but not in `pivot_values` (0.1's `pivot_unlisted` item): its name as
/// its column would be named, its value (`v`, `t`) and rows.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Unlisted {
    pub(super) name: String,
    pub(super) v: Value,
    pub(super) t: &'static str,
    pub(super) rows: usize,
}

/// A derive's result (0.1's `Derived`, as the tool needs it).
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Derived {
    pub(super) address: String,
    /// How its text reads as numbers, where that is known.
    pub(super) settings: Option<ReadSettings>,
    pub(super) columns: Vec<String>,
    pub(super) key_columns: usize,
    pub(super) types: Vec<&'static str>,
    pub(super) rows: Vec<Vec<Value>>,
    pub(super) unrounded: Vec<Vec<Value>>,
    pub(super) sources: Vec<Vec<Vec<String>>>,
    /// Per row, per column, the one cell a value came from, where it came from one: its row
    /// (a table's own, a dataset's position) and column (from 0).
    pub(super) single: Vec<Vec<Option<(u32, usize)>>>,
    /// The decimals `round` asks for, by measure (a pivoted measure's columns alike).
    pub(super) digits: Vec<(String, i32)>,
    pub(super) matched: usize,
    pub(super) used: usize,
    pub(super) groups: usize,
    pub(super) left_out: Vec<(String, Vec<(&'static str, Count)>)>,
    pub(super) excluded: Vec<(String, Vec<(&'static str, Count)>)>,
    pub(super) coerced: Vec<(String, Count)>,
    pub(super) cleaned: Vec<(String, Count)>,
    pub(super) unmatched: Vec<(String, Count)>,
    pub(super) not_compared: Vec<(String, Count)>,
    pub(super) loosened: Vec<(String, Count)>,
    pub(super) notes: Vec<String>,
    /// What the filters are said to have done ([`filters`]).
    pub(super) filters: Filters,
    pub(super) hidden: Count,
    pub(super) totals: Vec<(String, Total)>,
    /// Each pivot column by name.
    pub(super) pivot_columns: Vec<(String, Pivoted)>,
    pub(super) pivot_unlisted: Vec<Unlisted>,
    pub(super) source_key: Option<String>,
    pub(super) cache: Option<Cache>,
    /// Why cells of the columns read are not calculated.
    pub(super) uncalculated: Uncalculated,
    pub(super) date1904: bool,
    /// What a join, fill and split did, when the rows were staged.
    pub(super) staged: Staged,
}

/// What the result is cut and ordered by, as the tool gives it.
pub(super) struct Order<'a> {
    pub(super) sort: &'a [DeriveSort],
    pub(super) top: Option<i64>,
    pub(super) round: Option<i64>,
}

/// One result row as built: its values, sort keys, sources and single cells.
pub(super) struct Built {
    pub(super) values: Vec<Value>,
    pub(super) keys: Vec<Option<SortKey>>,
    pub(super) sources: Vec<Vec<String>>,
    pub(super) single: Vec<Option<(u32, usize)>>,
}

/// The output type of `m` (0.1's `_output_type`).
fn output_type(m: &Measure, plan: &Plan) -> &'static str {
    match m.function {
        "count" | "distinct" => "number",
        "share" => "percent",
        _ => m.offset.map_or("blank", |o| plan.type_of(o)),
    }
}

/// One output column of a measure: its name, the measure, and the pivot value whose cells it
/// reads (`None` without a pivot).
type MeasureColumn<'p> = (String, &'p Measure, Option<&'p PivotKey>);

/// The result of `plan` over what `state` kept (0.1's `_finish`).
///
/// # Errors
/// A sort key or `round` refused; past the limits on rows and values.
pub(super) fn finish(
    plan: &Plan,
    state: &State,
    sourcing: &Sourcing<'_>,
    order: &Order<'_>,
) -> Result<Derived, DeriveError> {
    let names = sourcing.names();
    let keys: Vec<String> = plan
        .group
        .iter()
        .map(|(g, _)| g.clone())
        .chain(plan.bins.iter().map(|b| b.name.clone()))
        .collect();
    let key_columns = keys.len();
    let pivoted = plan.pivot.as_ref().map(|p| {
        let values = p.listed.as_deref().unwrap_or(&state.pivots);
        Pivot::columns(values, &plan.measures, &keys)
    });
    let measure_columns = measure_columns(plan, pivoted.as_deref());
    let columns: Vec<String> = keys
        .iter()
        .cloned()
        .chain(measure_columns.iter().map(|(name, _, _)| name.clone()))
        .collect();
    let types: Vec<&'static str> = plan
        .group
        .iter()
        .map(|(_, o)| plan.type_of(*o))
        .chain(plan.bins.iter().map(|_| "text"))
        .chain(measure_columns.iter().map(|(_, m, _)| output_type(m, plan)))
        .collect();
    let (digits, column_digits) = digits(plan, &measure_columns, order.round)?;
    let built = built(plan, state, sourcing, &measure_columns)?;
    let groups = built.len();
    let mut built = sorted_by(plan, built, order.sort, (&keys, &columns))?;
    if let Some(top) = order.top {
        built.truncate(usize::try_from(top).unwrap_or(0));
    }
    limits(built.len(), columns.len())?;
    let unrounded: Vec<Vec<Value>> = built.iter().map(|b| b.values.clone()).collect();
    let rows = rounded(&unrounded, &columns, &column_digits);
    let single = built.iter().map(|b| b.single.clone()).collect();
    let name_of = |o: usize| names.get(o).cloned().unwrap_or_default();
    let by_offset = |found: &[(usize, Count)]| {
        let mut out: Vec<(usize, Count)> = found.to_vec();
        out.sort_by_key(|(o, _)| *o);
        out.into_iter().map(|(o, c)| (name_of(o), c)).collect::<Vec<_>>()
    };
    Ok(Derived {
        address: sourcing.address(),
        settings: None,
        columns,
        key_columns,
        types,
        sources: built.into_iter().map(|b| b.sources).collect(),
        single,
        rows,
        unrounded,
        digits,
        matched: state.matched,
        used: state.used,
        groups,
        left_out: state
            .left_out
            .iter()
            .map(|(c, found)| (c.clone(), in_order(found)))
            .collect(),
        excluded: excluded(plan, state),
        coerced: coerced(plan, state),
        cleaned: by_offset(&state.cleaned),
        unmatched: by_offset(&state.unmatched),
        not_compared: state.not_compared.clone(),
        loosened: state.loosened.clone(),
        notes: notes(plan),
        filters: filters(plan, state),
        hidden: state.hidden.clone(),
        totals: totals(plan, state, sourcing),
        pivot_columns: pivot_columns(pivoted.as_deref().unwrap_or_default()),
        pivot_unlisted: unlisted(state),
        source_key: sourcing.source_key(),
        cache: cache(&state.cache, sourcing),
        date1904: plan.date1904,
        uncalculated: Uncalculated::default(),
        staged: Staged::default(),
    })
}

/// The output columns of the measures: one each, or with a pivot `pivoted`'s.
fn measure_columns<'p>(plan: &'p Plan, pivoted: Option<&'p [PivotColumn<'p>]>) -> Vec<MeasureColumn<'p>> {
    match pivoted {
        None => plan.measures.iter().map(|m| (m.name.clone(), m, None)).collect(),
        Some(pivoted) => pivoted
            .iter()
            .map(|c| (c.name.clone(), c.measure, Some(&c.value.key)))
            .collect(),
    }
}

/// Decimals by name.
type Digits = Vec<(String, i32)>;

/// The decimals `round` asks for, by measure (of those whose values are numbers), and by
/// output column: a pivoted measure's columns each its measure's.
///
/// # Errors
/// As [`super::plan::digits`]'s.
fn digits(
    plan: &Plan,
    measure_columns: &[MeasureColumn<'_>],
    round: Option<i64>,
) -> Result<(Digits, Digits), DeriveError> {
    let numeric: Vec<String> = plan
        .measures
        .iter()
        .filter(|m| !matches!(m.function, "count" | "distinct") && NUMBERS.contains(&output_type(m, plan)))
        .map(|m| m.name.clone())
        .collect();
    let by_measure = super::plan::digits(round, &numeric)?;
    let by_column = measure_columns
        .iter()
        .filter_map(|(name, m, _)| {
            by_measure
                .iter()
                .find(|(n, _)| *n == m.name)
                .map(|(_, d)| (name.clone(), *d))
        })
        .collect();
    Ok((by_measure, by_column))
}

/// `built` sorted by `sort` (see [`sorted`]): a refusal lists the output columns, or with a
/// pivot the key columns and measures, since its values name its columns and are content.
fn sorted_by(
    plan: &Plan,
    built: Vec<Built>,
    sort: &[DeriveSort],
    (keys, columns): (&[String], &[String]),
) -> Result<Vec<Built>, DeriveError> {
    if plan.pivot.is_some() {
        let named: Vec<String> = keys
            .iter()
            .chain(plan.measures.iter().map(|m| &m.name))
            .cloned()
            .collect();
        return sorted(built, sort, columns, (&named, &[]), true);
    }
    let read: Vec<(String, String)> = plan
        .measures
        .iter()
        .filter_map(|m| m.column.as_ref().map(|c| (fold(c), m.name.clone())))
        .collect();
    sorted(built, sort, columns, (columns, &read), false)
}

/// Each pivot column by name: its measure and value.
fn pivot_columns(pivoted: &[PivotColumn<'_>]) -> Vec<(String, Pivoted)> {
    pivoted
        .iter()
        .map(|c| {
            let pivoted = Pivoted {
                measure: c.measure.name.clone(),
                v: c.value.v.clone(),
                t: c.value.t(),
            };
            (c.name.clone(), pivoted)
        })
        .collect()
}

/// The pivot values met but not listed, named as their columns would be.
fn unlisted(state: &State) -> Vec<Unlisted> {
    state
        .unlisted
        .iter()
        .map(|(value, rows)| Unlisted {
            name: value.label(),
            v: value.v.clone(),
            t: value.t(),
            rows: *rows,
        })
        .collect()
}

/// One row per group in the order first met; one row without `group_by`, of no rows when
/// none was used; with bins, every bin of every group (every bin once without `group_by`).
///
/// # Errors
/// More groups with their bins than a result holds.
fn built(
    plan: &Plan,
    state: &State,
    sourcing: &Sourcing<'_>,
    measures: &[MeasureColumn<'_>],
) -> Result<Vec<Built>, DeriveError> {
    let empty = Group::default();
    let row_of = |parts: &GroupKey, shown: &[Value], group: &Group| {
        row_of(plan, (state, sourcing), (parts, shown), group, measures)
    };
    let Some(bins) = &plan.bins else {
        if plan.group.is_empty() {
            let group = state.groups.first().map_or(&empty, |(_, g)| g);
            return Ok(vec![row_of(&Vec::new(), &group.shown, group)]);
        }
        return Ok(state
            .groups
            .iter()
            .map(|(parts, group)| row_of(parts, &group.shown, group))
            .collect());
    };
    // the groups' keys without their bins, in the order first met, each with its values shown
    let width = plan.group.len();
    let mut order: Vec<(GroupKey, &[Value])> = Vec::new();
    for (key, group) in &state.groups {
        let parts: GroupKey = key.iter().take(width).cloned().collect();
        if !order.iter().any(|(k, _)| *k == parts) {
            order.push((parts, &group.shown));
        }
    }
    if plan.group.is_empty() && order.is_empty() {
        order.push((Vec::new(), &[]));
    }
    let slots = order.len() * bins.labels.len();
    if slots > MAX_GROUPS {
        return Err(DeriveError::new(
            "too_many_groups",
            format!("more than {MAX_GROUPS} groups with their bins; give fewer edges or filter the rows (where)"),
            "bins",
        ));
    }
    let mut rows = Vec::with_capacity(slots);
    for (parts, shown) in order {
        for index in 0..bins.labels.len() {
            let mut key = parts.clone();
            key.push(("bin", Part::Bin(index)));
            let group = state.group(&key).unwrap_or(&empty);
            let mut row = row_of(&key, shown, group);
            let bin_at = plan.group.len();
            #[allow(clippy::cast_precision_loss)] // a bin's place is well under 2^53
            row.keys.insert(bin_at, Some(SortKey::Number(index as f64)));
            row.values
                .insert(bin_at, Value::from(bins.labels.get(index).cloned().unwrap_or_default()));
            row.sources.insert(bin_at, sourcing.sources(bins.offset, &group.runs));
            row.single
                .insert(bin_at, group.runs.single(group.count).map(|r| (r, bins.offset)));
            rows.push(row);
        }
    }
    Ok(rows)
}

/// A group's row: its key values, then its measures' values (`measures`: per pivot value
/// with a pivot), each with its sort key and sources.
fn row_of(
    plan: &Plan,
    (state, sourcing): (&State, &Sourcing<'_>),
    (parts, shown): (&GroupKey, &[Value]),
    group: &Group,
    measures: &[MeasureColumn<'_>],
) -> Built {
    let width = plan.group.len() + measures.len();
    let mut row = Built {
        values: Vec::with_capacity(width),
        keys: Vec::with_capacity(width),
        sources: Vec::with_capacity(width),
        single: Vec::with_capacity(width),
    };
    for (k, (_, offset)) in plan.group.iter().enumerate() {
        let shown = shown.get(k).cloned().unwrap_or(Value::Null);
        let t = parts.get(k).map_or("blank", |(t, _)| *t);
        row.keys.push(typed_key(t, parts.get(k).map(|(_, p)| p), &shown));
        row.values.push(shown);
        row.sources.push(sourcing.sources(*offset, &group.runs));
        row.single.push(group.runs.single(group.count).map(|r| (r, *offset)));
    }
    let none = Runs::default();
    for (_, m, pivot) in measures {
        let cell = group.cell(*pivot);
        let (value, key) = value_of(m, cell, plan, state);
        row.values.push(value);
        row.keys.push(key);
        let offset = m.offset.unwrap_or(plan.row_offset);
        let (runs, count) = match (cell, m.offset) {
            (None, _) => (&none, 0),
            (Some(cell), None) => (&cell.runs, cell.count),
            (Some(cell), Some(o)) => cell
                .accs
                .iter()
                .find(|(x, _)| *x == o)
                .map_or((&none, 0), |(_, acc)| (&acc.runs, acc.count)),
        };
        row.sources.push(sourcing.sources(offset, runs));
        row.single.push(runs.single(count).map(|r| (r, offset)));
    }
    row
}

/// The limits on a result's rows and values.
fn limits(rows: usize, columns: usize) -> Result<(), DeriveError> {
    if rows > MAX_ROWS {
        return Err(DeriveError::new(
            "too_many_rows",
            format!("{rows} rows, more than {MAX_ROWS}; give top, filter the rows (where) or group by fewer columns"),
            "top",
        ));
    }
    let cells = rows * columns;
    if cells > MAX_CELLS {
        return Err(DeriveError::new(
            "too_many_cells",
            format!("{cells} values, more than {MAX_CELLS}; give top or fewer measures or pivot values"),
            "top",
        ));
    }
    Ok(())
}

/// The rows with each rounded column's computed numbers rounded half away from zero.
fn rounded(unrounded: &[Vec<Value>], columns: &[String], digits: &[(String, i32)]) -> Vec<Vec<Value>> {
    unrounded
        .iter()
        .map(|row| {
            row.iter()
                .zip(columns)
                .map(|(v, c)| match (digits.iter().find(|(n, _)| n == c), v.as_f64()) {
                    (Some((_, d)), Some(x)) if v.is_f64() => Value::from(round_half_away(x, *d)),
                    _ => v.clone(),
                })
                .collect()
        })
        .collect()
}

/// The cells each measure left out, by reason.
fn excluded(plan: &Plan, state: &State) -> Vec<(String, Vec<(&'static str, Count)>)> {
    let mut excluded = Vec::new();
    for m in &plan.measures {
        let Some(o) = m.offset else { continue };
        if let Some((_, found)) = state.excluded.iter().find(|(x, _)| *x == o) {
            excluded.push((m.name.clone(), in_order(found)));
        }
    }
    excluded
}

/// The cells read as numbers or dates: per measure (by name), the bins', per group column,
/// then the pivot's (0.1's order).
fn coerced(plan: &Plan, state: &State) -> Vec<(String, Count)> {
    let mut coerced: Vec<(String, Count)> = Vec::new();
    for m in &plan.measures {
        let Some(o) = m.offset else { continue };
        if let Some((_, found)) = state.coerced.iter().find(|(x, _)| *x == o) {
            coerced.push((m.name.clone(), found.clone()));
        }
    }
    if let Some(bins) = plan.bins.as_ref().filter(|_| state.coerced_bins.count > 0) {
        coerced.push((bins.name.clone(), state.coerced_bins.clone()));
    }
    for (column, o) in &plan.group {
        if let Some((_, found)) = state.coerced_groups.iter().find(|(x, _)| x == o) {
            coerced.push((column.clone(), found.clone()));
        }
    }
    if let Some(pivot) = &plan.pivot {
        if let Some((_, found)) = state.coerced_groups.iter().find(|(x, _)| *x == pivot.offset) {
            coerced.push((pivot.column.clone(), found.clone()));
        }
    }
    coerced
}

/// The formula caches the values came from (0.1's `_cache`): those read, and a dataset's own
/// when derived from one.
fn cache(counted: &[(&'static str, i64)], sourcing: &Sourcing<'_>) -> Option<Cache> {
    let mut total: Vec<(&str, i64)> = counted.to_vec();
    if let Sourcing::Dataset(table) = sourcing {
        if let Some(own) = table.dataset.cache() {
            for status in CACHE_STATUSES.iter().copied().chain([CACHE_EXTERNAL]) {
                let n = i64::try_from(own.count(status)).unwrap_or(i64::MAX);
                if n == 0 {
                    continue;
                }
                match total.iter_mut().find(|(k, _)| *k == status) {
                    Some((_, c)) => *c += n,
                    None => total.push((status, n)),
                }
            }
        }
    }
    Cache::new(&total).ok().flatten()
}

/// What each `share` is a fraction of.
fn totals(plan: &Plan, state: &State, sourcing: &Sourcing<'_>) -> Vec<(String, Total)> {
    let mut totals = Vec::new();
    for m in plan.measures.iter().filter(|m| m.function == "share") {
        let total = match m.offset {
            None => {
                let runs = state
                    .groups
                    .iter()
                    .fold(Runs::default(), |runs, (_, g)| runs.merged(&g.runs));
                Total {
                    value: Value::from(state.used),
                    sources: sourcing.sources(plan.row_offset, &runs),
                    count: state.used,
                }
            }
            Some(o) => {
                let Some((_, (partials, runs, n))) = state.totals.iter().find(|(x, _)| *x == o) else {
                    continue;
                };
                Total {
                    value: Value::from(partials.sum()),
                    sources: sourcing.sources(o, runs),
                    count: *n,
                }
            }
        };
        totals.push((m.name.clone(), total));
    }
    totals
}

/// What the filters note (a loose test's reading, a date compared as text), once each.
pub(super) fn notes(plan: &Plan) -> Vec<String> {
    let mut notes: Vec<String> = Vec::new();
    for test in &plan.tests {
        for note in test.notes(plan.type_of(test.offset)) {
            if !notes.contains(&note) {
                notes.push(note);
            }
        }
    }
    notes
}

/// What the filters are said to have done: the values read without their quotes, and, where
/// no row matched, the filters that find none.
pub(super) fn filters(plan: &Plan, state: &State) -> Filters {
    let (unmatched, together) = if state.matched == 0 {
        let types = plan.tests.iter().map(|t| (t, plan.type_of(t.offset)));
        unmatched(types.zip(&state.watches))
    } else {
        (Vec::new(), None)
    };
    Filters {
        unquoted: plan.unquoted.clone(),
        unmatched,
        together,
    }
}

/// Counts by reason, in the order results list them.
fn in_order(found: &[(&'static str, Count)]) -> Vec<(&'static str, Count)> {
    REASONS
        .iter()
        .filter_map(|r| found.iter().find(|(x, _)| x == r).cloned())
        .collect()
}

/// A measure's value in one group's cell (none: no rows), and its sort key (0.1's `_value`).
fn value_of(m: &Measure, cell: Option<&Cell>, plan: &Plan, state: &State) -> (Value, Option<SortKey>) {
    let Some(offset) = m.offset else {
        let n = cell.map_or(0, |c| c.count);
        if m.function == "count" {
            return (Value::from(n), Some(count_key(n)));
        }
        let share = i64::try_from(n)
            .ok()
            .zip(i64::try_from(state.used).ok())
            .filter(|(n, used)| *n > 0 && *used > 0)
            .and_then(|(n, used)| Ratio::of(n, used))
            .map(|r| r.to_f64());
        return number(share);
    };
    let acc: Option<&Acc> = cell.and_then(|c| c.accs.iter().find(|(o, _)| *o == offset).map(|(_, a)| a));
    match m.function {
        "count" => {
            let n = acc.map_or(0, |a| a.count);
            return (Value::from(n), Some(count_key(n)));
        }
        "distinct" => {
            let n = acc.map_or(0, Acc::distinct);
            return (Value::from(n), Some(count_key(n)));
        }
        _ => {}
    }
    let Some(acc) = acc.filter(|a| a.count > 0) else {
        return (Value::Null, None);
    };
    let t = plan.type_of(offset);
    match m.function {
        "sum" => number(acc.partials.as_ref().map(ooxml_sheets::exact::Partials::sum)),
        "share" => {
            let total = state
                .totals
                .iter()
                .find(|(o, _)| *o == offset)
                .map(|(_, (p, _, _))| p.exact());
            let share = acc
                .partials
                .as_ref()
                .zip(total)
                .and_then(|(p, total)| p.exact().div(&total))
                .map(|r| r.to_f64());
            number(share)
        }
        "min" | "max" | "first" | "last" => {
            let (value, key) = match m.function {
                "min" => acc.low.as_ref().map(|(u, v)| (v.clone(), text_key(u, "number"))),
                "max" => acc.high.as_ref().map(|(u, v)| (v.clone(), text_key(u, "number"))),
                "first" => acc.first.as_ref().map(|(k, v)| (v.clone(), k.clone())),
                _ => acc.last.as_ref().map(|(k, v)| (v.clone(), k.clone())),
            }
            .unzip();
            (value.unwrap_or(Value::Null), key)
        }
        _ => central(m.function == "mean", acc, t, plan.date1904),
    }
}

/// A mean or median, exact, rounded once to a double; a moment's shown as its column shows
/// moments, sorted by its serial.
fn central(mean: bool, acc: &Acc, t: &str, date1904: bool) -> (Value, Option<SortKey>) {
    let exact = if mean {
        acc.partials
            .as_ref()
            .and_then(|p| p.exact().div_int(i64::try_from(acc.count).unwrap_or(i64::MAX)))
    } else {
        acc.kept.as_deref().and_then(median)
    };
    let Some(exact) = exact else { return (Value::Null, None) };
    if NUMBERS.contains(&t) {
        return number(Some(exact.to_f64()));
    }
    debug_assert!(MOMENTS.contains(&t));
    let serial = if t == "date" {
        exact.to_f64()
    } else {
        exact.div_int(MS_PER_DAY).map_or(0.0, |r| r.to_f64())
    };
    let kind = match t {
        "date" => FormatKind::Date,
        "time" => FormatKind::Time,
        _ => FormatKind::DateTime,
    };
    let shown = serial_text(serial, kind, date1904, t == "time" && acc.elapsed);
    (
        shown.map_or(Value::Null, Value::from),
        Some(SortKey::Number(exact.to_f64())),
    )
}

/// A count's sort key.
#[allow(clippy::cast_precision_loss)] // a count is well under 2^53
fn count_key(n: usize) -> SortKey {
    SortKey::Number(n as f64)
}

/// A computed number as a value and its sort key; none: `None`.
fn number(x: Option<f64>) -> (Value, Option<SortKey>) {
    match x {
        Some(x) => (Value::from(x), Some(SortKey::Number(x))),
        None => (Value::Null, None),
    }
}

/// The exact median of `values` (0.1's: the middle value, or the exact mean of the middle
/// two).
fn median(values: &[f64]) -> Option<Ratio> {
    let mut ordered = values.to_vec();
    ordered.sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
    let n = ordered.len();
    let upper = Ratio::from_f64(*ordered.get(n / 2)?);
    if n % 2 == 1 {
        return Some(upper);
    }
    let lower = Ratio::from_f64(*ordered.get(n / 2 - 1)?);
    lower.add(&upper).div_int(2)
}

/// `built` sorted by `sort` over the output `columns` (0.1's `_sorted`): values without a
/// value last either way, ties in the groups' order; a name that is no output column refused,
/// listing `named` (with a `pivot`, the columns not named by its values, which are content)
/// and suggesting the one meant (`read`: an input column's measure, by the column folded).
pub(super) fn sorted(
    mut built: Vec<Built>,
    sort: &[DeriveSort],
    columns: &[String],
    (named, read): (&[String], &[(String, String)]),
    pivot: bool,
) -> Result<Vec<Built>, DeriveError> {
    let mut keys: Vec<(usize, bool)> = Vec::with_capacity(sort.len());
    for by in sort {
        let folded = fold(&by.column);
        let Some(at) = columns.iter().position(|c| fold(c) == folded) else {
            return Err(
                DeriveError::new("bad_sort", not_output(&by.column, (named, read), pivot), "sort")
                    .options(named.iter().cloned()),
            );
        };
        keys.push((at, by.desc.unwrap_or(false)));
    }
    for (at, desc) in keys.into_iter().rev() {
        let (mut own, none): (Vec<Built>, Vec<Built>) = built
            .into_iter()
            .partition(|b| b.keys.get(at).is_some_and(Option::is_some));
        own.sort_by(|a, b| {
            let ordering = match (a.keys.get(at), b.keys.get(at)) {
                (Some(Some(x)), Some(Some(y))) => x.compare(y),
                _ => Ordering::Equal,
            };
            if desc {
                ordering.reverse()
            } else {
                ordering
            }
        });
        own.extend(none);
        built = own;
    }
    Ok(built)
}

/// Why `name` sorts nothing (0.1's `_not_output`): the output columns, and the one most
/// likely meant -- a measure of the input column named, else the nearest name.
fn not_output(name: &str, (named, read): (&[String], &[(String, String)]), pivot: bool) -> String {
    let mut text = format!("sort names an output column: one of {}", named.join(", "));
    if pivot {
        text.push_str(" or a pivot's (see pivot_columns)");
    }
    let folded = fold(name);
    if let Some((_, meant)) = read.iter().find(|(c, _)| *c == folded) {
        if named.contains(meant) {
            return format!(
                "{text}; {} is an input column: did you mean {}, its measure?",
                repr_str(name),
                repr_str(meant)
            );
        }
    }
    let options: Vec<&str> = named.iter().map(String::as_str).collect();
    match ooxml_base::difflib::close::close_match(name, &options) {
        Some(found) => format!("{text}; did you mean {}?", repr_str(&found)),
        None => text,
    }
}

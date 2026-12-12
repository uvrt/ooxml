//! A table's rows grouped by the values of columns, each group with its counts, distinct
//! counts, sums, least and greatest values and means ([`group`]); and the cell-wise grouping
//! a join's rows are grouped by (`join_group`).

use super::select::TopK;
use super::{
    columns, matches, place, source, table, tests, Cell, Column, ColumnType, Condition, QueryError, Scan, SortKey,
    Source,
};
use crate::Store;
use arrow_array::cast::AsArray;
use arrow_array::types::{Float64Type, Int32Type, Int64Type};
use arrow_array::{Array, ArrayRef};
use std::collections::{HashMap, HashSet};

/// The most groups a grouping makes unless it says otherwise ([`Grouping::max_groups`]).
pub const MAX_GROUPS: usize = 100_000;

/// What a measure gives of a column's values in a group. Blank values are passed over (and
/// counted: [`Groups::blanks`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Measure {
    /// The values that are not blank.
    Count,
    /// Their sum: numbers only. Integers are added exactly, and the sum is an integer while
    /// it fits 64 bits, a float past that.
    Sum,
    /// The least.
    Min,
    /// The greatest.
    Max,
    /// Their mean, a float: numbers only.
    Mean,
    /// The distinct values that are not blank.
    CountDistinct,
}

impl Measure {
    /// Its name, as a call writes it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Count => "count",
            Self::Sum => "sum",
            Self::Min => "min",
            Self::Max => "max",
            Self::Mean => "mean",
            Self::CountDistinct => "count_distinct",
        }
    }

    /// The measures a column of `kind` takes.
    #[must_use]
    pub fn valid_for(kind: ColumnType) -> &'static [Measure] {
        match kind {
            ColumnType::Int | ColumnType::Float => &[
                Self::Count,
                Self::CountDistinct,
                Self::Sum,
                Self::Min,
                Self::Max,
                Self::Mean,
            ],
            _ => &[Self::Count, Self::CountDistinct, Self::Min, Self::Max],
        }
    }
}

/// One value a grouping gives per group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Aggregate {
    /// The group's rows, named `count`.
    Rows,
    /// A measure of a column, named `<measure>(<column>)`: `sum(amount)`.
    Of(Measure, String),
}

impl Aggregate {
    /// Its name in the answer, and in a sort key.
    #[must_use]
    pub fn name(&self) -> String {
        match self {
            Self::Rows => "count".to_owned(),
            Self::Of(m, c) => format!("{}({c})", m.name()),
        }
    }
}

/// A grouping of one table's rows that meet a filter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grouping {
    /// The columns whose values make a group, in this order; none: one group of every row.
    /// Rows blank in a column make a group of their own.
    pub by: Vec<String>,
    /// The values each group gives.
    pub measures: Vec<Aggregate>,
    /// The conditions a row meets to count, all of them.
    pub filter: Vec<Condition>,
    /// The groups' order: by a `by` column or an aggregate's name, blanks last; the largest
    /// groups (by rows) first when empty; between groups the keys tie, by the `by` columns,
    /// ascending.
    pub sort: Vec<SortKey>,
    /// The groups to pass over first.
    pub offset: u64,
    /// The most groups to give.
    pub limit: usize,
    /// The most groups to make: past it the grouping is refused (`max_groups`).
    pub max_groups: usize,
}

impl Default for Grouping {
    /// No groups asked for yet: 100 groups a page, at most [`MAX_GROUPS`].
    fn default() -> Self {
        Self {
            by: Vec::new(),
            measures: Vec::new(),
            filter: Vec::new(),
            sort: Vec::new(),
            offset: 0,
            limit: 100,
            max_groups: MAX_GROUPS,
        }
    }
}

/// One group: its `by` values, and its aggregates' values.
#[derive(Debug, Clone)]
pub struct Group {
    /// Its values of the `by` columns.
    pub keys: Vec<Cell>,
    /// Its rows.
    pub rows: u64,
    /// Its aggregates' values, in the order asked for: blank where a sum, a least or
    /// greatest value or a mean had no value.
    pub values: Vec<Cell>,
}

/// A grouping's page of groups.
#[derive(Debug, Clone)]
pub struct Groups {
    /// Where it comes from: every column it read has its reading.
    pub source: Source,
    /// The `by` columns.
    pub keys: Vec<Column>,
    /// The aggregates' names (`count`, `sum(amount)`).
    pub measures: Vec<String>,
    /// The page of groups.
    pub groups: Vec<Group>,
    /// The groups, before the offset and the limit.
    pub total: u64,
    /// The rows that meet the filter.
    pub rows: u64,
    /// Per aggregate, the blank values it passed over (0 for `count`).
    pub blanks: Vec<u64>,
}

/// The groups of `store`'s table `name` that `grouping` asks for.
///
/// # Errors
/// No such table or column; a measure, operator or value that does not fit its column; more
/// groups than `max_groups` (a narrower filter, or fewer `by` columns, answers); the store
/// cannot be read; cancelled.
pub fn group(store: &Store, name: &str, grouping: &Grouping, scan: Scan<'_>) -> Result<Groups, QueryError> {
    let table = table(store, name)?;
    let all = columns(table)?;
    let tests = tests(table, &all, &grouping.filter)?;
    let by: Vec<(usize, Column)> = grouping
        .by
        .iter()
        .map(|c| place(table, &all, c))
        .collect::<Result<_, _>>()?;
    let mut accs: Vec<Acc> = grouping
        .measures
        .iter()
        .map(|m| Acc::new(table, &all, m))
        .collect::<Result<_, _>>()?;
    let mut keys = Keys::new(by.len());
    if by.is_empty() {
        keys.group(&[], false);
    }
    let (rows, _) = matches(table, &tests, scan, |chunk, _, mask| {
        let passing: Vec<usize> = mask.iter().enumerate().filter(|(_, &m)| m).map(|(i, _)| i).collect();
        let parts: Vec<Vec<u32>> = by
            .iter()
            .enumerate()
            .map(|(k, (c, column))| {
                let array = table.column_chunk(*c, chunk, scan.cache)?;
                Ok(keys.parts(k, &array, column.kind, &passing))
            })
            .collect::<Result<_, QueryError>>()?;
        let mut buf = vec![0u32; by.len()];
        let mut ids = Vec::with_capacity(passing.len());
        for j in 0..passing.len() {
            for (slot, part) in buf.iter_mut().zip(&parts) {
                *slot = part.get(j).copied().unwrap_or_default();
            }
            ids.push(keys.group(&buf, true));
        }
        if keys.groups.len() > grouping.max_groups {
            return Err(QueryError::Limit {
                limit: "max_groups",
                max: grouping.max_groups as u64,
                found: None,
                way_out: "add a where condition, or group by fewer columns",
            });
        }
        for acc in &mut accs {
            acc.add(table, chunk, scan, &passing, &ids, keys.groups.len())?;
        }
        Ok(())
    })?;
    let n = keys.groups.len();
    let mut groups = keys.groups(&accs);
    let names: Vec<String> = grouping.measures.iter().map(Aggregate::name).collect();
    let by_names: Vec<&str> = by.iter().map(|(_, c)| c.name.as_str()).collect();
    let page = page(&mut groups, grouping, &by_names, &names)?;
    let mut used: Vec<&str> = by.iter().map(|(_, c)| c.name.as_str()).collect();
    used.extend(grouping.measures.iter().filter_map(|m| match m {
        Aggregate::Of(_, c) => Some(c.as_str()),
        Aggregate::Rows => None,
    }));
    used.extend(grouping.filter.iter().map(|c| c.column.as_str()));
    Ok(Groups {
        source: source(store, table, &used),
        keys: by.into_iter().map(|(_, c)| c).collect(),
        measures: names,
        groups: page,
        total: n as u64,
        rows,
        blanks: accs.iter().map(|a| a.blanks).collect(),
    })
}

/// `groups` (in the order they came) sorted as `grouping` asks, from its offset, at most
/// its limit.
pub(super) fn page(
    groups: &mut Vec<Group>,
    grouping: &Grouping,
    by: &[&str],
    names: &[String],
) -> Result<Vec<Group>, QueryError> {
    // Each sort key: (a `by` column, or an aggregate) and descending.
    let keys: Vec<((bool, usize), bool)> = grouping
        .sort
        .iter()
        .map(|k| {
            let at_by = by.iter().position(|c| *c == k.column).map(|i| (true, i));
            let at_measure = || names.iter().position(|n| *n == k.column).map(|i| (false, i));
            at_by
                .or_else(at_measure)
                .map(|at| (at, k.desc))
                .ok_or_else(|| QueryError::NoColumn {
                    table: "groups".to_owned(),
                    column: k.column.clone(),
                    columns: by
                        .iter()
                        .map(|c| (*c).to_owned())
                        .chain(names.iter().cloned())
                        .collect(),
                })
        })
        .collect::<Result<_, _>>()?;
    let cell = |g: &Group, (is_by, i): (bool, usize)| {
        if (is_by, i) == (false, names.len()) {
            return Cell::Int(i64::try_from(g.rows).unwrap_or(i64::MAX));
        }
        let cells = if is_by { &g.keys } else { &g.values };
        cells.get(i).cloned().unwrap_or(Cell::Blank)
    };
    // No sort: the largest groups first (their rows: an extra key past the aggregates).
    let rows_key = (false, names.len());
    let mut order: Vec<((bool, usize), bool)> = keys;
    if order.is_empty() {
        order.push((rows_key, true));
    }
    order.extend((0..by.len()).map(|i| ((true, i), false)));
    let wanted = usize::try_from(grouping.offset)
        .unwrap_or(usize::MAX)
        .saturating_add(grouping.limit);
    let mut best = TopK::new(wanted, order.iter().map(|&(_, desc)| desc).collect());
    for (g, group) in groups.iter().enumerate() {
        let mut cells = order.iter().map(|&(at, _)| cell(group, at));
        if let Some(first) = cells.next() {
            if best.hopeless(&first) {
                continue;
            }
            best.push(std::iter::once(first).chain(cells).collect(), g as u64);
        } else {
            best.push(Vec::new(), g as u64);
        }
    }
    let from = usize::try_from(grouping.offset).unwrap_or(usize::MAX);
    let picked: Vec<usize> = best.finish().into_iter().skip(from).map(|g| g as usize).collect();
    let mut taken: Vec<Option<Group>> = std::mem::take(groups).into_iter().map(Some).collect();
    Ok(picked
        .into_iter()
        .filter_map(|g| taken.get_mut(g).and_then(Option::take))
        .collect())
}

/// The groups met so far: each `by` column's distinct values (its parts, numbered as they
/// come), and each group as its parts, numbered as it comes.
pub(super) struct Keys {
    ids: Vec<HashMap<Cell, u32>>,
    values: Vec<Vec<Cell>>,
    groups: HashMap<Box<[u32]>, u32>,
    order: Vec<Box<[u32]>>,
    /// Each group's rows.
    rows: Vec<u64>,
}

impl Keys {
    pub(super) fn new(columns: usize) -> Self {
        Self {
            ids: vec![HashMap::new(); columns],
            values: vec![Vec::new(); columns],
            groups: HashMap::new(),
            order: Vec::new(),
            rows: Vec::new(),
        }
    }

    /// The number of `cell` among `by` column `k`'s parts.
    pub(super) fn part(&mut self, k: usize, cell: Cell) -> u32 {
        let (Some(ids), Some(values)) = (self.ids.get_mut(k), self.values.get_mut(k)) else {
            return 0;
        };
        *ids.entry(cell).or_insert_with_key(|cell| {
            values.push(cell.clone());
            (values.len() - 1) as u32
        })
    }

    /// The parts of `by` column `k` of the rows `passing` of `array` (one chunk): a
    /// dictionary's values read once each.
    fn parts(&mut self, k: usize, array: &ArrayRef, kind: ColumnType, passing: &[usize]) -> Vec<u32> {
        if let Some(dict) = array.as_dictionary_opt::<Int32Type>() {
            let strings = dict.values().as_string::<i32>();
            let mut known: Vec<Option<u32>> = vec![None; strings.len()];
            let blank = self.part(k, Cell::Blank);
            let keys = dict.keys();
            return passing
                .iter()
                .map(|&i| {
                    let Some(at) = keys.is_valid(i).then(|| usize::try_from(keys.value(i)).ok()).flatten() else {
                        return blank;
                    };
                    match known.get(at).copied().flatten() {
                        Some(part) => part,
                        None => {
                            let part = self.part(k, Cell::Text(strings.value(at).into()));
                            if let Some(slot) = known.get_mut(at) {
                                *slot = Some(part);
                            }
                            part
                        }
                    }
                })
                .collect();
        }
        passing
            .iter()
            .map(|&i| self.part(k, Cell::at(array, kind, i)))
            .collect()
    }

    /// Every group, as it came: its keys, and the values of `accs`.
    pub(super) fn groups(&self, accs: &[Acc]) -> Vec<Group> {
        let values: Vec<Vec<Cell>> = accs.iter().map(|a| a.finish(self.order.len())).collect();
        let at = |cells: &[Cell], i: usize| cells.get(i).cloned().unwrap_or(Cell::Blank);
        self.order
            .iter()
            .enumerate()
            .map(|(g, parts)| Group {
                keys: parts
                    .iter()
                    .zip(&self.values)
                    .map(|(&p, cells)| at(cells, p as usize))
                    .collect(),
                values: values.iter().map(|v| at(v, g)).collect(),
                rows: self.rows.get(g).copied().unwrap_or(0),
            })
            .collect()
    }

    /// The number of the group of `parts`, a row of it counted (`counted`).
    pub(super) fn group(&mut self, parts: &[u32], counted: bool) -> u32 {
        let g = match self.groups.get(parts) {
            Some(&g) => g,
            None => {
                let g = self.order.len() as u32;
                self.groups.insert(parts.into(), g);
                self.order.push(parts.into());
                self.rows.push(0);
                g
            }
        };
        if counted {
            if let Some(n) = self.rows.get_mut(g as usize) {
                *n += 1;
            }
        }
        g
    }

    /// The groups met so far.
    pub(super) fn len(&self) -> usize {
        self.order.len()
    }
}

/// `cell` in place of the least (or `greatest`) value so far, `best`, where it is less (or
/// greater), or where there is none yet.
fn keep_best(best: &mut Cell, cell: Cell, greatest: bool) {
    let better = if greatest {
        cell.order(best).is_gt()
    } else {
        cell.order(best).is_lt()
    };
    if best.is_blank() || better {
        *best = cell;
    }
}

/// One aggregate's values per group, as they add up.
pub(super) struct Acc {
    /// The column's place (none for the rows).
    column: Option<(usize, ColumnType)>,
    sums: Sums,
    /// Blank values passed over.
    pub(super) blanks: u64,
}

enum Sums {
    /// Rows, or values that are not blank.
    Count(Vec<u64>),
    /// Integers' sums (exact) and counts; `mean` gives their mean.
    Ints { sum: Vec<i128>, n: Vec<u64>, mean: bool },
    /// Floats' sums and counts.
    Floats { sum: Vec<f64>, n: Vec<u64>, mean: bool },
    /// The least (or greatest) value so far.
    Best { best: Vec<Cell>, greatest: bool },
    /// The distinct values so far.
    Distinct(Vec<HashSet<Cell>>),
}

impl Acc {
    fn new(table: &crate::Table, all: &[Column], aggregate: &Aggregate) -> Result<Self, QueryError> {
        let Aggregate::Of(measure, name) = aggregate else {
            return Ok(Self::rows());
        };
        let (at, column) = place(table, all, name)?;
        Self::of(*measure, at, &column)
    }

    /// The count of a group's rows.
    pub(super) fn rows() -> Self {
        Self {
            column: None,
            sums: Sums::Count(Vec::new()),
            blanks: 0,
        }
    }

    /// `measure` of `column`, at `at` of its table.
    ///
    /// # Errors
    /// A measure the column's type does not take.
    pub(super) fn of(measure: Measure, at: usize, column: &Column) -> Result<Self, QueryError> {
        let measure = &measure;
        let kind = column.kind;
        if !Measure::valid_for(kind).contains(measure) {
            return Err(QueryError::WrongOp {
                column: column.name.clone(),
                op: measure.name(),
                kind: kind.label(),
                ops: Measure::valid_for(kind).iter().map(|m| m.name()).collect(),
            });
        }
        let mean = *measure == Measure::Mean;
        let sums = match (measure, kind) {
            (Measure::Count, _) => Sums::Count(Vec::new()),
            (Measure::CountDistinct, _) => Sums::Distinct(Vec::new()),
            (Measure::Min | Measure::Max, _) => Sums::Best {
                best: Vec::new(),
                greatest: *measure == Measure::Max,
            },
            (_, ColumnType::Int) => Sums::Ints {
                sum: Vec::new(),
                n: Vec::new(),
                mean,
            },
            _ => Sums::Floats {
                sum: Vec::new(),
                n: Vec::new(),
                mean,
            },
        };
        Ok(Self {
            column: Some((at, kind)),
            sums,
            blanks: 0,
        })
    }

    /// Adds the rows `passing` of chunk `chunk`, of the groups `ids`; `groups` in all.
    fn add(
        &mut self,
        table: &crate::Table,
        chunk: usize,
        scan: Scan<'_>,
        passing: &[usize],
        ids: &[u32],
        groups: usize,
    ) -> Result<(), QueryError> {
        let rows = passing.iter().zip(ids.iter().map(|&g| g as usize));
        let Some((at, kind)) = self.column else {
            if let Sums::Count(n) = &mut self.sums {
                n.resize(groups, 0);
                for (_, g) in rows {
                    if let Some(n) = n.get_mut(g) {
                        *n += 1;
                    }
                }
            }
            return Ok(());
        };
        let array = table.column_chunk(at, chunk, scan.cache)?;
        let mut blanks = 0u64;
        match &mut self.sums {
            Sums::Count(n) => {
                n.resize(groups, 0);
                for (&i, g) in rows {
                    match n.get_mut(g) {
                        Some(n) if array.is_valid(i) => *n += 1,
                        _ => blanks += 1,
                    }
                }
            }
            Sums::Ints { sum, n, .. } => {
                sum.resize(groups, 0);
                n.resize(groups, 0);
                let values = array.as_primitive::<Int64Type>();
                for (&i, g) in rows {
                    match (sum.get_mut(g), n.get_mut(g)) {
                        (Some(s), Some(n)) if values.is_valid(i) => {
                            *s += i128::from(values.value(i));
                            *n += 1;
                        }
                        _ => blanks += 1,
                    }
                }
            }
            Sums::Floats { sum, n, .. } => {
                sum.resize(groups, 0.0);
                n.resize(groups, 0);
                let values = array.as_primitive::<Float64Type>();
                for (&i, g) in rows {
                    match (sum.get_mut(g), n.get_mut(g)) {
                        (Some(s), Some(n)) if values.is_valid(i) => {
                            *s += values.value(i);
                            *n += 1;
                        }
                        _ => blanks += 1,
                    }
                }
            }
            Sums::Best { best, greatest } => {
                best.resize(groups, Cell::Blank);
                for (&i, g) in rows {
                    if array.is_null(i) {
                        blanks += 1;
                        continue;
                    }
                    if let Some(b) = best.get_mut(g) {
                        keep_best(b, Cell::at(&array, kind, i), *greatest);
                    }
                }
            }
            Sums::Distinct(sets) => {
                sets.resize_with(groups, HashSet::new);
                for (&i, g) in rows {
                    match sets.get_mut(g) {
                        Some(set) if array.is_valid(i) => {
                            set.insert(Cell::at(&array, kind, i));
                        }
                        _ => blanks += 1,
                    }
                }
            }
        }
        self.blanks += blanks;
        Ok(())
    }

    /// Adds one row's value `cell` (of this aggregate's column; any for the rows) to group
    /// `g`.
    pub(super) fn add_cell(&mut self, g: usize, cell: Cell) {
        let size = g + 1;
        if self.column.is_some() && cell.is_blank() {
            self.blanks += 1;
            return;
        }
        match &mut self.sums {
            Sums::Count(n) => {
                if n.len() < size {
                    n.resize(size, 0);
                }
                if let Some(n) = n.get_mut(g) {
                    *n += 1;
                }
            }
            Sums::Ints { sum, n, .. } => {
                if sum.len() < size {
                    sum.resize(size, 0);
                    n.resize(size, 0);
                }
                if let (Some(s), Some(n), Cell::Int(v)) = (sum.get_mut(g), n.get_mut(g), cell) {
                    *s += i128::from(v);
                    *n += 1;
                }
            }
            Sums::Floats { sum, n, .. } => {
                if sum.len() < size {
                    sum.resize(size, 0.0);
                    n.resize(size, 0);
                }
                let v = match cell {
                    Cell::Float(v) => v,
                    #[allow(clippy::cast_precision_loss)]
                    Cell::Int(v) => v as f64,
                    _ => return,
                };
                if let (Some(s), Some(n)) = (sum.get_mut(g), n.get_mut(g)) {
                    *s += v;
                    *n += 1;
                }
            }
            Sums::Best { best, greatest } => {
                if best.len() < size {
                    best.resize(size, Cell::Blank);
                }
                if let Some(b) = best.get_mut(g) {
                    keep_best(b, cell, *greatest);
                }
            }
            Sums::Distinct(sets) => {
                if sets.len() < size {
                    sets.resize_with(size, HashSet::new);
                }
                if let Some(set) = sets.get_mut(g) {
                    set.insert(cell);
                }
            }
        }
    }

    /// Each of the `groups` groups' value.
    fn finish(&self, groups: usize) -> Vec<Cell> {
        let at = |v: &[u64], g: usize| v.get(g).copied().unwrap_or(0);
        (0..groups)
            .map(|g| match &self.sums {
                Sums::Count(n) => Cell::Int(i64::try_from(at(n, g)).unwrap_or(i64::MAX)),
                Sums::Ints { sum, n, mean } => match (sum.get(g), at(n, g)) {
                    (Some(_), 0) | (None, _) => Cell::Blank,
                    (Some(&s), n) if *mean => Cell::Float(s as f64 / n as f64),
                    (Some(&s), _) => i64::try_from(s).map_or(Cell::Float(s as f64), Cell::Int),
                },
                Sums::Floats { sum, n, mean } => match (sum.get(g), at(n, g)) {
                    (Some(_), 0) | (None, _) => Cell::Blank,
                    (Some(&s), n) if *mean => Cell::Float(s / n as f64),
                    (Some(&s), _) => Cell::Float(s),
                },
                Sums::Best { best, .. } => best.get(g).cloned().unwrap_or(Cell::Blank),
                Sums::Distinct(sets) => {
                    Cell::Int(sets.get(g).map_or(0, |s| i64::try_from(s.len()).unwrap_or(i64::MAX)))
                }
            })
            .collect()
    }
}

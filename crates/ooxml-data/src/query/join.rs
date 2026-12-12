//! The rows of two tables joined, of one store or of two ([`join`]): a child table with its
//! parent by `#parent`, or any two tables by key columns; the right's rows filtered before
//! they join, and the left's rows without a match (an anti join); and the joined rows grouped
//! ([`join_group`]).

use super::group::{page as group_page, Acc, Keys};
use super::select::TopK;
use super::{
    columns, matches, source, table, Aggregate, Cell, Column, ColumnType, Condition, Group, Grouping, QueryError, Scan,
    SortKey, Source,
};
use crate::format::PARENT;
use crate::{Store, Table};
use arrow_array::cast::AsArray;
use arrow_array::types::Int32Type;
use arrow_array::{Array, ArrayRef};
use std::collections::HashMap;

/// The most joined rows a join makes unless it says otherwise ([`Join::max_rows`]).
pub const MAX_JOIN_ROWS: u64 = 1_000_000;

/// The bytes a joined row takes while a join runs: its row on each side.
const PAIR_BYTES: u64 = 16;

/// Which rows of the left table a join gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoinKind {
    /// Those with a match on the right.
    Inner,
    /// Every one: those without a match once, blank on the right.
    Left,
    /// Those without a match, once each, with the left's columns alone.
    Anti,
}

/// One side of a join: a table of a store.
#[derive(Debug, Clone, Copy)]
pub struct Side<'a> {
    /// The store.
    pub store: &'a Store,
    /// The table's name.
    pub table: &'a str,
}

/// A join of two tables, then its filter, sort and page over the joined rows.
///
/// A column is named as in its table where only one side has the name, and as
/// `left.<name>` or `right.<name>` where both do (a bare name both have is the left's when
/// the two are joined on it, and refused otherwise).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Join {
    /// The key columns, a left one with a right one each: rows join where every pair is
    /// equal and none is blank. Numbers compare by value (an int with a float); other types
    /// only with themselves. Empty: a child table joins its parent by `#parent`.
    pub on: Vec<(String, String)>,
    /// Inner, left or anti.
    pub kind: JoinKind,
    /// The conditions a right row meets to join at all, all of them, named as the right
    /// table names its columns: a row that fails one matches nothing (so a left join keeps
    /// every left row, an anti join the left rows without a passing match).
    pub right_filter: Vec<Condition>,
    /// The columns to give, in this order; every column of the left, then of the right,
    /// when empty.
    pub columns: Vec<String>,
    /// The conditions the joined rows meet, all of them. A left join's row without a match
    /// is blank in every right column; an anti join has no right columns.
    pub filter: Vec<Condition>,
    /// The joined rows' order; by the left row, then the right, when empty (and between
    /// rows the keys tie).
    pub sort: Vec<SortKey>,
    /// The joined rows to pass over first.
    pub offset: u64,
    /// The most joined rows to give.
    pub limit: usize,
    /// The most joined rows to make (before the offset and the limit): past it, or past the
    /// chunk cache's budget, the join is refused.
    pub max_rows: u64,
}

impl Default for Join {
    /// A child table with its parent, 100 rows a page, at most [`MAX_JOIN_ROWS`].
    fn default() -> Self {
        Self {
            on: Vec::new(),
            kind: JoinKind::Inner,
            right_filter: Vec::new(),
            columns: Vec::new(),
            filter: Vec::new(),
            sort: Vec::new(),
            offset: 0,
            limit: 100,
            max_rows: MAX_JOIN_ROWS,
        }
    }
}

/// One column of a join's answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinColumn {
    /// Its name in the join (`left.id` where both sides have `id`).
    pub name: String,
    /// From the left table, or the right.
    pub left: bool,
    /// The column, as its table names it.
    pub column: Column,
}

/// A join's page of rows.
#[derive(Debug, Clone)]
pub struct Joined {
    /// Where the left side comes from.
    pub left: Source,
    /// Where the right side comes from.
    pub right: Source,
    /// The key columns joined (`#row` with `#parent` for a child table).
    pub on: Vec<(String, String)>,
    /// Its columns.
    pub columns: Vec<JoinColumn>,
    /// Each row's place in each table (from 0); no right row where a left join had no
    /// match.
    pub rows: Vec<(u64, Option<u64>)>,
    /// Each row's values, one per column.
    pub cells: Vec<Vec<Cell>>,
    /// The joined rows that meet the filter, before the offset and the limit.
    pub total: u64,
}

/// No right row: a left join's row without a match.
const NONE: u64 = u64::MAX;

/// `left` joined with `right` as `join` asks.
///
/// # Errors
/// No such table or column; a bare name both sides have; key columns whose types do not
/// compare; no `on` for tables that are not parent and child; an operator or value that does
/// not fit its column; more joined rows than `max_rows` or the chunk cache's budget holds;
/// the store cannot be read; cancelled.
pub fn join(left: Side<'_>, right: Side<'_>, join: &Join, scan: Scan<'_>) -> Result<Joined, QueryError> {
    let sides = Sides::new(left, right, join)?;
    let masks = Masks::new(&sides, join, scan)?;
    let pairs = sides.pairs(&masks, join.max_rows, scan)?;
    let page = sides.page(&pairs, join, scan)?;
    let mut readers: Vec<Reader<'_>> = sides.shown.iter().map(|c| sides.reader(c)).collect();
    let mut cells = Vec::with_capacity(page.len());
    for &(l, r) in &page {
        cells.push(
            readers
                .iter_mut()
                .map(|x| x.cell(l, r, scan))
                .collect::<Result<Vec<_>, _>>()?,
        );
    }
    let used = |is_left: bool| -> Vec<&str> {
        sides
            .shown
            .iter()
            .chain(sides.sort.iter().map(|(c, _)| c))
            .filter(|c| c.left == is_left)
            .map(|c| c.column.name.as_str())
            .chain(sides.filter_names(is_left))
            .chain(sides.key_names(is_left))
            .collect()
    };
    let used = |is_left: bool| -> Vec<&str> {
        let mut names = used(is_left);
        if !is_left {
            names.extend(join.right_filter.iter().map(|c| c.column.as_str()));
        }
        names
    };
    Ok(Joined {
        total: pairs.len() as u64,
        left: source(left.store, sides.ltable, &used(true)),
        right: source(right.store, sides.rtable, &used(false)),
        on: sides.on_names(),
        columns: sides.shown.clone(),
        rows: page.iter().map(|&(l, r)| (l, (r != NONE).then_some(r))).collect(),
        cells,
    })
}

/// A join's rows grouped: a page of groups.
#[derive(Debug, Clone)]
pub struct JoinedGroups {
    /// Where the left side comes from.
    pub left: Source,
    /// Where the right side comes from.
    pub right: Source,
    /// The key columns joined (`#row` with `#parent` for a child table).
    pub on: Vec<(String, String)>,
    /// The `by` columns, as the join names them.
    pub keys: Vec<JoinColumn>,
    /// The aggregates' names (`count`, `count_distinct(left.id)`).
    pub measures: Vec<String>,
    /// The page of groups.
    pub groups: Vec<Group>,
    /// The groups, before the offset and the limit.
    pub total: u64,
    /// The joined rows that meet the filter.
    pub rows: u64,
    /// Per aggregate, the blank values it passed over (0 for `count`).
    pub blanks: Vec<u64>,
}

/// `left` joined with `right` as `join` asks (its columns, sort, offset and limit not read),
/// the joined rows grouped as `grouping` asks: its `by`, measures and sort name columns as the
/// join does (`left.id`); its filter is not read (the join's is).
///
/// # Errors
/// As [`join`]; a measure that does not fit its column; more groups than `max_groups`.
pub fn join_group(
    left: Side<'_>,
    right: Side<'_>,
    join: &Join,
    grouping: &Grouping,
    scan: Scan<'_>,
) -> Result<JoinedGroups, QueryError> {
    let plain = Join {
        columns: Vec::new(),
        sort: Vec::new(),
        ..join.clone()
    };
    let sides = Sides::new(left, right, &plain)?;
    let by: Vec<JoinColumn> = grouping.by.iter().map(|c| sides.resolve(c)).collect::<Result<_, _>>()?;
    let mut measured: Vec<(Acc, Option<JoinColumn>)> = Vec::with_capacity(grouping.measures.len());
    for aggregate in &grouping.measures {
        measured.push(match aggregate {
            Aggregate::Rows => (Acc::rows(), None),
            Aggregate::Of(measure, name) => {
                let column = sides.resolve(name)?;
                let named = Column {
                    name: column.name.clone(),
                    ..column.column.clone()
                };
                (Acc::of(*measure, 0, &named)?, Some(column))
            }
        });
    }
    let masks = Masks::new(&sides, &plain, scan)?;
    let pairs = sides.pairs(&masks, plain.max_rows, scan)?;
    let (keys, accs) = sides.tally(&pairs, (&by, measured), grouping.max_groups, scan)?;
    let total = keys.len() as u64;
    let mut groups = keys.groups(&accs);
    let names: Vec<String> = grouping.measures.iter().map(Aggregate::name).collect();
    let by_names: Vec<&str> = by.iter().map(|c| c.name.as_str()).collect();
    let page = group_page(&mut groups, grouping, &by_names, &names)?;
    let names_of = |is_left: bool| -> Vec<String> {
        let measure_columns = grouping.measures.iter().filter_map(|m| match m {
            Aggregate::Of(_, c) => sides.resolve(c).ok(),
            Aggregate::Rows => None,
        });
        let mut names: Vec<String> = by
            .iter()
            .cloned()
            .chain(measure_columns)
            .filter(|c| c.left == is_left)
            .map(|c| c.column.name)
            .chain(sides.filter_names(is_left).map(str::to_owned))
            .chain(sides.key_names(is_left).into_iter().map(str::to_owned))
            .collect();
        if !is_left {
            names.extend(join.right_filter.iter().map(|c| c.column.clone()));
        }
        names
    };
    let (lnames, rnames) = (names_of(true), names_of(false));
    Ok(JoinedGroups {
        left: source(left.store, sides.ltable, &strs(&lnames)),
        right: source(right.store, sides.rtable, &strs(&rnames)),
        on: sides.on_names(),
        keys: by,
        measures: names,
        groups: page,
        total,
        rows: pairs.len() as u64,
        blanks: accs.iter().map(|a| a.blanks).collect(),
    })
}

impl Sides<'_> {
    /// The joined rows `pairs` grouped by the `by` columns, each group's aggregates added up
    /// (`measured`: each aggregate with its column, none for the rows); past `max_groups`
    /// groups, refused.
    fn tally(
        &self,
        pairs: &[(u64, u64)],
        (by, mut measured): (&[JoinColumn], Vec<(Acc, Option<JoinColumn>)>),
        max_groups: usize,
        scan: Scan<'_>,
    ) -> Result<(Keys, Vec<Acc>), QueryError> {
        let mut by_readers: Vec<Reader<'_>> = by.iter().map(|c| self.reader(c)).collect();
        let mut readers: Vec<Option<Reader<'_>>> = measured
            .iter()
            .map(|(_, c)| c.as_ref().map(|c| self.reader(c)))
            .collect();
        let mut keys = Keys::new(by.len());
        if by.is_empty() {
            keys.group(&[], false);
        }
        let mut parts = vec![0u32; by.len()];
        for (at, &(l, r)) in pairs.iter().enumerate() {
            if at % 65_536 == 0 {
                scan.check(self.ltable)?;
            }
            for (k, (slot, reader)) in parts.iter_mut().zip(&mut by_readers).enumerate() {
                *slot = keys.part(k, reader.cell(l, r, scan)?);
            }
            let g = keys.group(&parts, true) as usize;
            if keys.len() > max_groups {
                return Err(QueryError::Limit {
                    limit: "max_groups",
                    max: max_groups as u64,
                    found: None,
                    way_out: "add a where condition, or group by fewer columns",
                });
            }
            for ((acc, _), reader) in measured.iter_mut().zip(&mut readers) {
                let cell = match reader {
                    Some(reader) => reader.cell(l, r, scan)?,
                    None => Cell::Blank,
                };
                acc.add_cell(g, cell);
            }
        }
        Ok((keys, measured.into_iter().map(|(acc, _)| acc).collect()))
    }
}

/// `names` borrowed.
fn strs(names: &[String]) -> Vec<&str> {
    names.iter().map(String::as_str).collect()
}

/// The rows of each side that meet the join's conditions on its columns (none: every row).
struct Masks {
    left: Option<Vec<bool>>,
    right: Option<Vec<bool>>,
    /// The right rows that join at all (the join's `right_filter`).
    joins: Option<Vec<bool>>,
    /// A left row without a match is given: an anti join; or a left join, each condition on
    /// a right column passing a blank (`blank`).
    unmatched: bool,
    /// A left row with a match is given (not an anti join).
    matched: bool,
}

impl Masks {
    fn new(sides: &Sides<'_>, join: &Join, scan: Scan<'_>) -> Result<Self, QueryError> {
        let kind = join.kind;
        let mask = |table: &Table, all: &[Column], conditions: &[Condition]| -> Result<Option<Vec<bool>>, QueryError> {
            let tests = super::tests(table, all, conditions)?;
            if tests.is_empty() {
                return Ok(None);
            }
            let mut mask = vec![false; usize::try_from(table.rows()).unwrap_or(usize::MAX)];
            matches(table, &tests, scan, |_, start, m| {
                let start = usize::try_from(start).unwrap_or(usize::MAX);
                for (i, &pass) in m.iter().enumerate() {
                    if let Some(slot) = mask.get_mut(start + i) {
                        *slot = pass;
                    }
                }
                Ok(())
            })?;
            Ok(Some(mask))
        };
        Ok(Self {
            left: mask(sides.ltable, &sides.lcols, &sides.lfilter)?,
            right: mask(sides.rtable, &sides.rcols, &sides.rfilter)?,
            joins: mask(sides.rtable, &sides.rcols, &join.right_filter)?,
            unmatched: kind == JoinKind::Anti
                || kind == JoinKind::Left && sides.rfilter.iter().all(|c| c.op == super::Op::Blank),
            matched: kind != JoinKind::Anti,
        })
    }

    fn passes(mask: &Option<Vec<bool>>, row: u64) -> bool {
        mask.as_ref().is_none_or(|m| {
            m.get(usize::try_from(row).unwrap_or(usize::MAX))
                .copied()
                .unwrap_or(false)
        })
    }

    fn left(&self, row: u64) -> bool {
        Self::passes(&self.left, row)
    }

    /// The right row `row` joins, and the joined row is given.
    fn right(&self, row: u64) -> bool {
        self.matched && Self::passes(&self.right, row) && self.joins(row)
    }

    /// The right row `row` joins at all.
    fn joins(&self, row: u64) -> bool {
        Self::passes(&self.joins, row)
    }
}

/// How the rows of the two sides match.
enum On {
    /// By the child's `#parent` (at its place).
    Parent { left_is_parent: bool, at: usize },
    /// By key columns, a left one and a right one each.
    Keys(Vec<Key>),
}

/// How a child table joins its parent, of one store: refused, with what would do, for
/// tables of two stores or that are not parent and child.
fn parent_relation(
    left: Side<'_>,
    right: Side<'_>,
    (ltable, lcols): (&Table, &[Column]),
    (rtable, rcols): (&Table, &[Column]),
) -> Result<On, QueryError> {
    let refuse = |why: String| QueryError::NoRelation {
        left: ltable.name().to_owned(),
        right: rtable.name().to_owned(),
        why,
    };
    let same =
        std::ptr::eq(left.store, right.store) || left.store.key_hex().is_some_and(|k| right.store.key_hex() == Some(k));
    if !same {
        return Err(refuse(
            "they are tables of two exports: give on, a key column of each".to_owned(),
        ));
    }
    let left_is_parent = rtable.parent() == Some(ltable.name());
    if !left_is_parent && ltable.parent() != Some(rtable.name()) {
        let children: Vec<&str> = left
            .store
            .tables()
            .filter(|t| t.parent() == Some(ltable.name()))
            .map(Table::name)
            .collect();
        return Err(refuse(format!(
            "give on, a key column of each, or join {:?} with a child of it ({})",
            ltable.name(),
            if children.is_empty() {
                "it has none".to_owned()
            } else {
                children.join(", ")
            }
        )));
    }
    let child = if left_is_parent { rcols } else { lcols };
    let at = child
        .iter()
        .position(|c| c.name == PARENT)
        .ok_or_else(|| refuse(format!("the child has no {PARENT} column: give on")))?;
    Ok(On::Parent { left_is_parent, at })
}

/// A pair of key columns: each one's place, type and name.
struct Key {
    left: (usize, ColumnType),
    right: (usize, ColumnType),
    lname: String,
    rname: String,
}

impl Key {
    /// The left table's column `l` with the right's `r`: numbers with numbers, any other
    /// type with itself.
    fn new(
        (ltable, lcols, l): (&Table, &[Column], &str),
        (rtable, rcols, r): (&Table, &[Column], &str),
    ) -> Result<Self, QueryError> {
        let (la, lc) = super::place(ltable, lcols, l)?;
        let (ra, rc) = super::place(rtable, rcols, r)?;
        let numbers = |k: ColumnType| matches!(k, ColumnType::Int | ColumnType::Float);
        if !(numbers(lc.kind) && numbers(rc.kind) || lc.kind.label() == rc.kind.label()) {
            return Err(QueryError::KeyTypes {
                left: lc.name,
                left_kind: lc.kind.label(),
                right: rc.name,
                right_kind: rc.kind.label(),
            });
        }
        Ok(Self {
            left: (la, lc.kind),
            right: (ra, rc.kind),
            lname: lc.name,
            rname: rc.name,
        })
    }
}

/// A join's two sides, its columns resolved.
struct Sides<'a> {
    ltable: &'a Table,
    rtable: &'a Table,
    lcols: Vec<Column>,
    rcols: Vec<Column>,
    on: On,
    shown: Vec<JoinColumn>,
    sort: Vec<(JoinColumn, bool)>,
    lfilter: Vec<Condition>,
    rfilter: Vec<Condition>,
    /// An anti join: the right's columns are not the join's.
    anti: bool,
}

impl<'a> Sides<'a> {
    fn new(left: Side<'a>, right: Side<'a>, join: &Join) -> Result<Self, QueryError> {
        let (ltable, rtable) = (table(left.store, left.table)?, table(right.store, right.table)?);
        let (lcols, rcols) = (columns(ltable)?, columns(rtable)?);
        let on = if join.on.is_empty() {
            parent_relation(left, right, (ltable, &lcols), (rtable, &rcols))?
        } else {
            On::Keys(
                join.on
                    .iter()
                    .map(|(l, r)| Key::new((ltable, &lcols, l), (rtable, &rcols, r)))
                    .collect::<Result<_, _>>()?,
            )
        };
        let mut sides = Self {
            ltable,
            rtable,
            lcols,
            rcols,
            on,
            shown: Vec::new(),
            sort: Vec::new(),
            lfilter: Vec::new(),
            rfilter: Vec::new(),
            anti: join.kind == JoinKind::Anti,
        };
        sides.shown = if join.columns.is_empty() {
            let right: &[Column] = if sides.anti { &[] } else { &sides.rcols };
            let all = sides
                .lcols
                .iter()
                .map(|c| (true, c))
                .chain(right.iter().map(|c| (false, c)));
            sides
                .names()
                .into_iter()
                .zip(all)
                .map(|(name, (left, c))| JoinColumn {
                    name,
                    left,
                    column: c.clone(),
                })
                .collect()
        } else {
            join.columns
                .iter()
                .map(|c| sides.resolve(c))
                .collect::<Result<_, _>>()?
        };
        sides.sort = join
            .sort
            .iter()
            .map(|k| Ok((sides.resolve(&k.column)?, k.desc)))
            .collect::<Result<_, QueryError>>()?;
        for condition in &join.filter {
            let column = sides.resolve(&condition.column)?;
            let mut c = condition.clone();
            c.column = column.column.name;
            if column.left {
                sides.lfilter.push(c);
            } else {
                sides.rfilter.push(c);
            }
        }
        Ok(sides)
    }

    /// The column a join names `name`.
    fn resolve(&self, name: &str) -> Result<JoinColumn, QueryError> {
        let find = |cols: &[Column], n: &str| cols.iter().find(|c| c.name == n).cloned();
        let rcols: &[Column] = if self.anti { &[] } else { &self.rcols };
        let column = |c: Column, left: bool| JoinColumn {
            name: name.to_owned(),
            left,
            column: c,
        };
        match (find(&self.lcols, name), find(rcols, name)) {
            (Some(l), None) => return Ok(column(l, true)),
            (None, Some(r)) => return Ok(column(r, false)),
            (Some(l), Some(_)) => {
                let joined_on =
                    matches!(&self.on, On::Keys(keys) if keys.iter().any(|k| k.lname == name && k.rname == name));
                if joined_on {
                    return Ok(column(l, true));
                }
                return Err(QueryError::Ambiguous {
                    column: name.to_owned(),
                    choices: vec![format!("left.{name}"), format!("right.{name}")],
                });
            }
            (None, None) => {}
        }
        let qualified = name
            .strip_prefix("left.")
            .and_then(|n| find(&self.lcols, n).map(|c| column(c, true)))
            .or_else(|| {
                name.strip_prefix("right.")
                    .and_then(|n| find(rcols, n).map(|c| column(c, false)))
            });
        qualified.ok_or_else(|| QueryError::NoColumn {
            table: format!("{} joined with {}", self.ltable.name(), self.rtable.name()),
            column: name.to_owned(),
            columns: self.names(),
        })
    }

    /// Every column's name in the join.
    fn names(&self) -> Vec<String> {
        let both = |n: &str, other: &[Column]| other.iter().any(|c| c.name == n);
        let rcols: &[Column] = if self.anti { &[] } else { &self.rcols };
        let l = self.lcols.iter().map(|c| {
            if both(&c.name, rcols) {
                format!("left.{}", c.name)
            } else {
                c.name.clone()
            }
        });
        let r = rcols.iter().map(|c| {
            if both(&c.name, &self.lcols) {
                format!("right.{}", c.name)
            } else {
                c.name.clone()
            }
        });
        l.chain(r).collect()
    }

    fn filter_names(&self, is_left: bool) -> impl Iterator<Item = &str> {
        let conditions = if is_left { &self.lfilter } else { &self.rfilter };
        conditions.iter().map(|c| c.column.as_str())
    }

    fn key_names(&self, is_left: bool) -> Vec<&str> {
        match &self.on {
            On::Keys(keys) => keys
                .iter()
                .map(|k| if is_left { k.lname.as_str() } else { k.rname.as_str() })
                .collect(),
            On::Parent { .. } => Vec::new(),
        }
    }

    /// The joined rows that meet the filter, by the left row then the right.
    fn pairs(&self, masks: &Masks, max_rows: u64, scan: Scan<'_>) -> Result<Vec<(u64, u64)>, QueryError> {
        let mut pairs = Pairs::new(max_rows, scan.cache.budget_bytes());
        let lrows = self.ltable.rows();
        match &self.on {
            On::Parent {
                left_is_parent: true,
                at,
            } => {
                // Each child row in its parent's order; a left join's parents without
                // children between them.
                let mut next = 0u64;
                each_cell(self.rtable, *at, scan, |r, cell| {
                    let Cell::Int(p) = cell else { return Ok(()) };
                    if !masks.joins(r) {
                        return Ok(());
                    }
                    let p = u64::try_from(p).unwrap_or(NONE);
                    if masks.unmatched {
                        for q in (next..p.min(lrows)).filter(|&q| masks.left(q)) {
                            pairs.push(q, NONE)?;
                        }
                    }
                    next = next.max(p.saturating_add(1));
                    if masks.left(p) && masks.right(r) {
                        pairs.push(p, r)?;
                    }
                    Ok(())
                })?;
                if masks.unmatched {
                    for q in (next..lrows).filter(|&q| masks.left(q)) {
                        pairs.push(q, NONE)?;
                    }
                }
            }
            On::Parent {
                left_is_parent: false,
                at,
            } => {
                // Every child row has its parent; it joins unless the parent fails the
                // right's filter.
                each_cell(self.ltable, *at, scan, |l, cell| {
                    if !masks.left(l) {
                        return Ok(());
                    }
                    let p = match cell {
                        Cell::Int(p) => u64::try_from(p).ok().filter(|&p| masks.joins(p)),
                        _ => None,
                    };
                    match p {
                        Some(p) if masks.right(p) => pairs.push(l, p),
                        None if masks.unmatched => pairs.push(l, NONE),
                        _ => Ok(()),
                    }
                })?;
            }
            On::Keys(keys) => self.key_pairs(keys, masks, &mut pairs, scan)?,
        }
        Ok(pairs.list)
    }

    /// The rows joined by `keys`: the smaller side's keys in a hash table, the other's
    /// looked up.
    fn key_pairs(&self, keys: &[Key], masks: &Masks, pairs: &mut Pairs, scan: Scan<'_>) -> Result<(), QueryError> {
        let lkeys: Vec<(usize, ColumnType)> = keys.iter().map(|k| k.left).collect();
        let rkeys: Vec<(usize, ColumnType)> = keys.iter().map(|k| k.right).collect();
        let lrows = masks
            .left
            .as_ref()
            .map_or(self.ltable.rows(), |m| m.iter().filter(|&&m| m).count() as u64);
        if lrows <= self.rtable.rows() {
            // The left is smaller: its rows' keys in the table, the right's looked up.
            let built = Built::new(self.ltable, &lkeys, |l| masks.left(l), scan)?;
            let mut matched = vec![false; usize::try_from(self.ltable.rows()).unwrap_or(0)];
            built.probe(self.rtable, &rkeys, scan, |r, list| {
                if !masks.joins(r) {
                    return Ok(());
                }
                for &l in list {
                    if let Some(m) = matched.get_mut(usize::try_from(l).unwrap_or(usize::MAX)) {
                        *m = true;
                    }
                    if masks.right(r) {
                        pairs.push(l, r)?;
                    }
                }
                Ok(())
            })?;
            if masks.unmatched {
                for (l, _) in matched.iter().enumerate().filter(|(l, &m)| !m && masks.left(*l as u64)) {
                    pairs.push(l as u64, NONE)?;
                }
            }
            pairs.list.sort_unstable();
            return Ok(());
        }
        // The right is smaller: every right row's key that joins in the table (its other
        // conditions decide after the match, so a left join knows a row that had one), the
        // left's looked up.
        let built = Built::new(self.rtable, &rkeys, |r| masks.joins(r), scan)?;
        each_left(self.ltable, &lkeys, &built, scan, |l, list| {
            if !masks.left(l) {
                return Ok(());
            }
            match list {
                Some(list) if !list.is_empty() => {
                    for &r in list.iter().filter(|&&r| masks.right(r)) {
                        pairs.push(l, r)?;
                    }
                }
                _ if masks.unmatched => pairs.push(l, NONE)?,
                _ => {}
            }
            Ok(())
        })
    }

    /// The page of `pairs`: sorted as `join` asks (by its keys, a top-k), from its offset,
    /// at most its limit.
    fn page(&self, pairs: &[(u64, u64)], join: &Join, scan: Scan<'_>) -> Result<Vec<(u64, u64)>, QueryError> {
        let from = usize::try_from(join.offset).unwrap_or(usize::MAX);
        if self.sort.is_empty() {
            return Ok(pairs.iter().skip(from).take(join.limit).copied().collect());
        }
        let mut best = TopK::new(
            from.saturating_add(join.limit),
            self.sort.iter().map(|&(_, desc)| desc).collect(),
        );
        let mut readers: Vec<Reader<'_>> = self.sort.iter().map(|(c, _)| self.reader(c)).collect();
        for (at, &(l, r)) in pairs.iter().enumerate() {
            if at % 65_536 == 0 {
                scan.check(self.ltable)?;
            }
            let mut cells = Vec::with_capacity(readers.len());
            for reader in &mut readers {
                cells.push(reader.cell(l, r, scan)?);
                if cells.len() == 1 && cells.first().is_some_and(|c| best.hopeless(c)) {
                    break;
                }
            }
            if cells.len() == readers.len() {
                best.push(cells, at as u64);
            }
        }
        Ok(best
            .finish()
            .into_iter()
            .skip(from)
            .filter_map(|at| pairs.get(usize::try_from(at).ok()?).copied())
            .collect())
    }

    fn on_names(&self) -> Vec<(String, String)> {
        match &self.on {
            On::Keys(keys) => keys.iter().map(|k| (k.lname.clone(), k.rname.clone())).collect(),
            On::Parent {
                left_is_parent: true, ..
            } => vec![("#row".to_owned(), PARENT.to_owned())],
            On::Parent {
                left_is_parent: false, ..
            } => vec![(PARENT.to_owned(), "#row".to_owned())],
        }
    }

    fn reader(&self, c: &JoinColumn) -> Reader<'a> {
        let (table, cols) = if c.left {
            (self.ltable, &self.lcols)
        } else {
            (self.rtable, &self.rcols)
        };
        Reader::new(
            table,
            cols.iter().position(|x| x.name == c.column.name).unwrap_or(0),
            c.column.kind,
            c.left,
        )
    }
}

/// The joined rows so far, within the row cap and the cache's budget.
struct Pairs {
    list: Vec<(u64, u64)>,
    max: u64,
    budget: u64,
}

impl Pairs {
    fn new(max: u64, budget: u64) -> Self {
        Self {
            list: Vec::new(),
            max,
            budget,
        }
    }

    fn push(&mut self, l: u64, r: u64) -> Result<(), QueryError> {
        let n = self.list.len() as u64 + 1;
        if n > self.max {
            return Err(QueryError::Limit {
                limit: "max_rows",
                max: self.max,
                found: None,
                way_out: "add a where condition, or join on more columns",
            });
        }
        if n.saturating_mul(PAIR_BYTES) > self.budget {
            return Err(QueryError::Limit {
                limit: "cache_bytes",
                max: self.budget,
                found: None,
                way_out: "add a where condition, or join on more columns",
            });
        }
        self.list.push((l, r));
        Ok(())
    }
}

/// Calls `each` with every row of the integer column `at` of `table` (a `#parent`) and its
/// value.
fn each_cell(
    table: &Table,
    at: usize,
    scan: Scan<'_>,
    mut each: impl FnMut(u64, Cell) -> Result<(), QueryError>,
) -> Result<(), QueryError> {
    let mut start = 0u64;
    for (chunk, &rows) in table.chunk_rows().iter().enumerate() {
        scan.check(table)?;
        let array = table.column_chunk(at, chunk, scan.cache)?;
        for i in 0..rows as usize {
            each(start + i as u64, Cell::at(&array, ColumnType::Int, i))?;
        }
        start += u64::from(rows);
    }
    Ok(())
}

/// The keys of one side's rows, each with the rows that have it, in row order.
struct Built {
    ids: HashMap<Vec<Cell>, usize>,
    rows: Vec<Vec<u64>>,
}

impl Built {
    /// The keys `keys` of the rows of `table` that `take` keeps; rows with a blank key are
    /// left out (a blank matches nothing).
    fn new(
        table: &Table,
        keys: &[(usize, ColumnType)],
        take: impl Fn(u64) -> bool,
        scan: Scan<'_>,
    ) -> Result<Self, QueryError> {
        let mut built = Self {
            ids: HashMap::new(),
            rows: Vec::new(),
        };
        chunk_keys(table, keys, scan, |row, key| {
            if take(row) {
                let id = *built.ids.entry(key).or_insert_with(|| {
                    built.rows.push(Vec::new());
                    built.rows.len() - 1
                });
                if let Some(list) = built.rows.get_mut(id) {
                    list.push(row);
                }
            }
            Ok(())
        })?;
        Ok(built)
    }

    /// Calls `each` with every row of `table` (by its `keys`) that has a key built, and
    /// the built rows with that key.
    fn probe(
        &self,
        table: &Table,
        keys: &[(usize, ColumnType)],
        scan: Scan<'_>,
        mut each: impl FnMut(u64, &[u64]) -> Result<(), QueryError>,
    ) -> Result<(), QueryError> {
        chunk_keys(table, keys, scan, |row, key| {
            match self.ids.get(&key).and_then(|&id| self.rows.get(id)) {
                Some(list) => each(row, list),
                None => Ok(()),
            }
        })
    }
}

/// Calls `each` with every row of `table` whose `keys` are none of them blank, and its key.
fn chunk_keys(
    table: &Table,
    keys: &[(usize, ColumnType)],
    scan: Scan<'_>,
    mut each: impl FnMut(u64, Vec<Cell>) -> Result<(), QueryError>,
) -> Result<(), QueryError> {
    let mut start = 0u64;
    for (chunk, &rows) in table.chunk_rows().iter().enumerate() {
        scan.check(table)?;
        let arrays: Vec<ArrayRef> = keys
            .iter()
            .map(|&(at, _)| table.column_chunk(at, chunk, scan.cache))
            .collect::<Result<_, _>>()?;
        'rows: for i in 0..rows as usize {
            let mut key = Vec::with_capacity(keys.len());
            for (array, &(_, kind)) in arrays.iter().zip(keys) {
                if array.is_null(i) {
                    continue 'rows;
                }
                key.push(Cell::at(array, kind, i));
            }
            each(start + i as u64, key)?;
        }
        start += u64::from(rows);
    }
    Ok(())
}

/// Calls `each` with every row of the left `table` and the right rows `built` with its key
/// (none for a blank key, or one not built). A single dictionary key is looked up once per
/// distinct value of a chunk.
fn each_left(
    table: &Table,
    keys: &[(usize, ColumnType)],
    built: &Built,
    scan: Scan<'_>,
    mut each: impl FnMut(u64, Option<&Vec<u64>>) -> Result<(), QueryError>,
) -> Result<(), QueryError> {
    let lookup = |key: &Vec<Cell>| built.ids.get(key).and_then(|&id| built.rows.get(id));
    let mut start = 0u64;
    for (chunk, &rows) in table.chunk_rows().iter().enumerate() {
        scan.check(table)?;
        let arrays: Vec<ArrayRef> = keys
            .iter()
            .map(|&(at, _)| table.column_chunk(at, chunk, scan.cache))
            .collect::<Result<_, _>>()?;
        let dict = match arrays.as_slice() {
            [one] => one.as_dictionary_opt::<Int32Type>(),
            _ => None,
        };
        if let Some(dict) = dict {
            let strings = dict.values().as_string::<i32>();
            let found: Vec<Option<&Vec<u64>>> = (0..strings.len())
                .map(|k| lookup(&vec![Cell::Text(strings.value(k).into())]))
                .collect();
            let ids = dict.keys();
            for i in 0..rows as usize {
                let list = ids
                    .is_valid(i)
                    .then(|| usize::try_from(ids.value(i)).ok())
                    .flatten()
                    .and_then(|k| found.get(k).copied().flatten());
                each(start + i as u64, list)?;
            }
        } else {
            for i in 0..rows as usize {
                let blank = arrays.iter().any(|a| a.is_null(i));
                let key: Vec<Cell> = if blank {
                    Vec::new()
                } else {
                    arrays
                        .iter()
                        .zip(keys)
                        .map(|(a, &(_, kind))| Cell::at(a, kind, i))
                        .collect()
                };
                each(start + i as u64, if blank { None } else { lookup(&key) })?;
            }
        }
        start += u64::from(rows);
    }
    Ok(())
}

/// One column of one side, read a row at a time, each chunk once.
struct Reader<'a> {
    table: &'a Table,
    at: usize,
    kind: ColumnType,
    left: bool,
    starts: Vec<u64>,
    chunk: Option<(usize, ArrayRef)>,
}

impl<'a> Reader<'a> {
    fn new(table: &'a Table, at: usize, kind: ColumnType, left: bool) -> Self {
        let mut starts = Vec::with_capacity(table.chunk_rows().len());
        let mut s = 0u64;
        for &n in table.chunk_rows() {
            starts.push(s);
            s += u64::from(n);
        }
        Self {
            table,
            at,
            kind,
            left,
            starts,
            chunk: None,
        }
    }

    /// The value of the joined row of left row `l` and right row `r` (blank for none).
    fn cell(&mut self, l: u64, r: u64, scan: Scan<'_>) -> Result<Cell, QueryError> {
        let row = if self.left { l } else { r };
        if row == NONE {
            return Ok(Cell::Blank);
        }
        let chunk = self.starts.partition_point(|&s| s <= row).saturating_sub(1);
        let array = match &self.chunk {
            Some((c, a)) if *c == chunk => a.clone(),
            _ => {
                let a = self.table.column_chunk(self.at, chunk, scan.cache)?;
                self.chunk = Some((chunk, a.clone()));
                a
            }
        };
        let i = usize::try_from(row - self.starts.get(chunk).copied().unwrap_or(0)).unwrap_or(0);
        Ok(Cell::at(&array, self.kind, i))
    }
}

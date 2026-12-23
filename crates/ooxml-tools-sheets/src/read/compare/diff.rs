//! Owns: two workbooks compared by table (xlsx-agent 0.1.43's `compare.py`, without the cell
//! compare): sheets by id ([`SheetChange`]), tables and regions by name, columns by name or
//! place ([`ColumnChange`]), rows by key -- a key two rows of one workbook share reported and
//! never paired ([`DuplicateKey`]), rows without a key counted ([`Unkeyed`]) -- and the cells
//! of paired rows by type, then value ([`CellChange`]), each row named for a reader by its
//! label column's text. With `cells`, every cell by address too ([`super::cells`]); tables
//! then only when named.
//!
//! Must not: change a workbook; give a key or value in an error.

use super::super::calculate::served;
use super::super::found::{pass_value, pass_window};
use super::super::read_error;
use super::cells::{compare_cells, CellsDiff};
use crate::call::BookCall;
use crate::dataset::key_text_of;
use ooxml_base::pyfmt::repr_str;
use ooxml_base::pystr::casefold;
use ooxml_sheets::address::{nearest, Column, Row, TableAddress};
use ooxml_sheets::source::{read_region, Region, SourceError, Uncalculated};
use ooxml_tools::ToolError;
use serde_json::{Map, Value};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

/// The most characters of a row's label; longer text is cut with `…`.
const LABEL_CHARS: usize = 60;
/// The most row positions an unkeyed count lists.
const FIRST_ADDRESSES: usize = 3;
/// What a compared cell keeps of the read (0.1's `_Kept`), in `as_dict`'s order.
const KEPT: [&str; 8] = ["a", "v", "t", "formula", "cache", "issue", "hidden", "external"];

/// A sheet `added`, `removed` or `renamed`, by its `sheetId` (by name without one).
#[derive(Debug)]
pub(super) struct SheetChange {
    pub(super) change: &'static str,
    pub(super) id: Option<i64>,
    pub(super) a: Option<String>,
    pub(super) b: Option<String>,
}

/// A column `added`, `removed` or `renamed`: its name in each workbook.
#[derive(Debug)]
pub(super) struct ColumnChange {
    pub(super) change: &'static str,
    pub(super) a: Option<String>,
    pub(super) b: Option<String>,
}

/// A row `added` (its key in `b` only) or `removed` (in `a` only): its key, its address by
/// key in its workbook (`at`), its label and its compared cells, as read.
#[derive(Debug)]
pub(super) struct RowChange {
    pub(super) change: &'static str,
    pub(super) key: String,
    pub(super) at: String,
    pub(super) label: Option<String>,
    pub(super) cells: Vec<Map<String, Value>>,
}

/// A cell of a paired row that differs: `changed`, `type`, `added` or `removed`; its row's
/// key, its column as `b` names it, its address by key in `b`, the row's label in `b`, and
/// the cell in each workbook, as read.
#[derive(Debug)]
pub(super) struct CellChange {
    pub(super) change: &'static str,
    pub(super) key: String,
    pub(super) column: String,
    pub(super) at: String,
    pub(super) label: Option<String>,
    pub(super) a: Map<String, Value>,
    pub(super) b: Map<String, Value>,
}

/// A key two or more rows of one workbook share: its rows in each, by position.
#[derive(Debug)]
pub(super) struct DuplicateKey {
    pub(super) key: String,
    pub(super) a: Vec<String>,
    pub(super) b: Vec<String>,
}

/// The rows whose key cell holds no key: how many, and the first by position.
#[derive(Debug, Default)]
pub(super) struct Unkeyed {
    pub(super) count: usize,
    pub(super) first: Vec<String>,
}

/// One table or region compared (0.1's `TableDiff`).
#[derive(Debug)]
pub(super) struct TableDiff {
    pub(super) a: String,
    pub(super) b: String,
    pub(super) range_a: String,
    pub(super) range_b: String,
    pub(super) key: String,
    pub(super) rows: (usize, usize),
    pub(super) paired: usize,
    pub(super) unchanged: usize,
    pub(super) columns: Vec<ColumnChange>,
    pub(super) duplicates: Vec<DuplicateKey>,
    pub(super) unkeyed: (Unkeyed, Unkeyed),
    pub(super) added: Vec<RowChange>,
    pub(super) removed: Vec<RowChange>,
    pub(super) changed: Vec<CellChange>,
    /// The compared columns, as `b` names them.
    pub(super) compared: Vec<String>,
    pub(super) label: Option<String>,
    pub(super) formula_key: bool,
    /// The cells of paired rows not compared, a formula of one side without a value; and
    /// those compared by a value as last saved that Excel would calculate again.
    pub(super) not_compared: usize,
    pub(super) old_values: usize,
    /// Why formula cells of the key and compared columns are not calculated, `a`'s and `b`'s.
    pub(super) uncalculated: (Uncalculated, Uncalculated),
}

impl TableDiff {
    /// The changes counted by kind, zeros left out, in 0.1's order.
    pub(super) fn totals(&self) -> Vec<(&'static str, usize)> {
        let out = [
            ("columns", self.columns.len()),
            ("duplicate_key", self.duplicates.len()),
            ("unkeyed", self.unkeyed.0.count + self.unkeyed.1.count),
            ("rows_added", self.added.len()),
            ("rows_removed", self.removed.len()),
            ("cells_changed", self.changed.len()),
        ];
        out.into_iter().filter(|(_, n)| *n > 0).collect()
    }
}

/// Two workbooks compared (0.1's `Diff`).
#[derive(Debug)]
pub(super) struct Diff {
    pub(super) sheets: Vec<SheetChange>,
    pub(super) tables: Vec<TableDiff>,
    pub(super) tables_added: Vec<String>,
    pub(super) tables_removed: Vec<String>,
    /// Every cell by address, when asked.
    pub(super) cells: Option<CellsDiff>,
}

impl Diff {
    /// Every change counted by kind over every table and, with `cells`, every cell's by kind,
    /// zeros left out, each kind where it is first met.
    pub(super) fn totals(&self) -> Vec<(&'static str, usize)> {
        let mut out = vec![
            ("sheets", self.sheets.len()),
            ("unmatched_tables", self.tables_added.len() + self.tables_removed.len()),
        ];
        for table in &self.tables {
            for (name, n) in table.totals() {
                match out.iter_mut().find(|(k, _)| *k == name) {
                    Some(found) => found.1 += n,
                    None => out.push((name, n)),
                }
            }
        }
        if let Some(cells) = &self.cells {
            out.extend(cells.totals());
        }
        out.retain(|(_, n)| *n > 0);
        out
    }
}

/// What the comparison is asked: the tables (each `a`'s name and `b`'s; every table and
/// declared region of one name in both when `None`), the key column and the columns whose
/// cells are compared.
pub(super) struct Asked<'q> {
    pub(super) pairs: Option<Vec<(String, String)>>,
    pub(super) key: Option<&'q str>,
    pub(super) columns: Option<&'q [String]>,
    /// The cell compare by address (`None`: not asked), with the formulas' text or not.
    pub(super) cells: Option<bool>,
}

/// `a` (the older workbook) against `b` (the newer), as `asked` says (0.1's `compare`).
pub(super) fn compare(a: &BookCall<'_>, b: &BookCall<'_>, asked: &Asked<'_>) -> Result<Diff, ToolError> {
    let (pairs, tables_added, tables_removed) = match &asked.pairs {
        None if asked.cells.is_some() => (Vec::new(), Vec::new(), Vec::new()),
        None => every_pair(a, b),
        Some(named) => {
            let mut pairs = Vec::new();
            for (first, second) in named {
                pairs.push((region(a, first)?, region(b, second)?));
            }
            (pairs, Vec::new(), Vec::new())
        }
    };
    let mut tables = Vec::new();
    for (old, new) in &pairs {
        tables.push(table((a, old), (b, new), asked)?);
    }
    let sheets = sheets(a, b);
    let cells = match asked.cells {
        Some(formula_text) => Some(compare_cells(a, b, formula_text, sheets.len())?),
        None => None,
    };
    Ok(Diff {
        sheets,
        tables,
        tables_added,
        tables_removed,
        cells,
    })
}

/// The sheets added, removed and renamed, by id (by name, case aside, without one); a
/// sheet withheld from the model is no sheet.
fn sheets(a: &BookCall<'_>, b: &BookCall<'_>) -> Vec<SheetChange> {
    let shown = |call: &BookCall<'_>| -> Vec<(Option<i64>, String)> {
        call.book
            .sheets()
            .iter()
            .filter(|s| !call.regions.sheet_withheld(&s.name))
            .map(|s| (s.id, s.name.clone()))
            .collect()
    };
    let ident = |(id, name): &(Option<i64>, String)| match id {
        Some(id) => (Some(*id), String::new()),
        None => (None, casefold(name)),
    };
    let (old, new) = (shown(a), shown(b));
    let later: HashMap<_, &String> = new.iter().map(|s| (ident(s), &s.1)).collect();
    let earlier: HashSet<_> = old.iter().map(ident).collect();
    let mut out = Vec::new();
    for sheet in &old {
        match later.get(&ident(sheet)) {
            None => out.push(SheetChange {
                change: "removed",
                id: sheet.0,
                a: Some(sheet.1.clone()),
                b: None,
            }),
            Some(other) if **other != sheet.1 => out.push(SheetChange {
                change: "renamed",
                id: sheet.0,
                a: Some(sheet.1.clone()),
                b: Some((*other).clone()),
            }),
            Some(_) => {}
        }
    }
    for sheet in &new {
        if !earlier.contains(&ident(sheet)) {
            out.push(SheetChange {
                change: "added",
                id: sheet.0,
                a: None,
                b: Some(sheet.1.clone()),
            });
        }
    }
    out
}

/// A pair of regions, each in its workbook.
type Pair<'r> = (Cow<'r, Region>, Cow<'r, Region>);

/// Every Excel table and declared region of one name (case aside) in both, in `a`'s order;
/// those in `b` only and in `a` only, by address.
fn every_pair<'r>(a: &BookCall<'r>, b: &BookCall<'r>) -> (Vec<Pair<'r>>, Vec<String>, Vec<String>) {
    let named = |call: &BookCall<'r>| -> Vec<(String, &'r Region)> {
        let mut out: Vec<(String, &'r Region)> = Vec::new();
        for region in call.regions.tables().chain(call.regions.declared()) {
            let name = casefold(&region.name);
            match out.iter_mut().find(|(k, _)| *k == name) {
                Some(found) => found.1 = region,
                None => out.push((name, region)),
            }
        }
        out
    };
    let (old, new) = (named(a), named(b));
    let find = |list: &[(String, &'r Region)], name: &str| list.iter().find(|(k, _)| k == name).map(|(_, r)| *r);
    let pairs = old
        .iter()
        .filter_map(|(name, region)| find(&new, name).map(|other| (Cow::Borrowed(*region), Cow::Borrowed(other))))
        .collect();
    let added = new
        .iter()
        .filter(|(name, _)| find(&old, name).is_none())
        .map(|(_, r)| r.whole_text())
        .collect();
    let removed = old
        .iter()
        .filter(|(name, _)| find(&new, name).is_none())
        .map(|(_, r)| r.whole_text())
        .collect();
    (pairs, added, removed)
}

/// The table, name or region `name` names in `call`'s workbook.
fn region<'r>(call: &BookCall<'r>, name: &str) -> Result<Cow<'r, Region>, ToolError> {
    let address = TableAddress::parse(name).map_err(super::super::address_error)?;
    call.regions
        .find(call.book, &address, call.sources, call.settings)
        .map_err(|e| read_error(call, e))
}

/// The columns paired (offset in `old`, offset in `new`), by name, case aside, and a renamed
/// column by its place; and the changes, renamed first, then added in `new`'s order, then
/// removed in `old`'s.
fn match_columns(old: &[String], new: &[String]) -> (Vec<(usize, usize)>, Vec<ColumnChange>) {
    let in_old: HashMap<String, usize> = old.iter().enumerate().map(|(i, n)| (casefold(n), i)).collect();
    let in_new: HashMap<String, usize> = new.iter().enumerate().map(|(i, n)| (casefold(n), i)).collect();
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    let mut changes = Vec::new();
    for (i, name) in old.iter().enumerate() {
        if let Some(j) = in_new.get(&casefold(name)) {
            pairs.push((i, *j));
        } else if let Some(renamed) = new.get(i).filter(|n| !in_old.contains_key(&casefold(n))) {
            pairs.push((i, i));
            changes.push(ColumnChange {
                change: "renamed",
                a: Some(name.clone()),
                b: Some(renamed.clone()),
            });
        }
    }
    let paired_new: HashSet<usize> = pairs.iter().map(|(_, j)| *j).collect();
    changes.extend(
        new.iter()
            .enumerate()
            .filter(|(j, _)| !paired_new.contains(j))
            .map(|(_, name)| ColumnChange {
                change: "added",
                a: None,
                b: Some(name.clone()),
            }),
    );
    changes.extend(
        old.iter()
            .enumerate()
            .filter(|(i, _)| !pairs.iter().any(|(p, _)| p == i))
            .map(|(_, name)| ColumnChange {
                change: "removed",
                a: Some(name.clone()),
                b: None,
            }),
    );
    (pairs, changes)
}

/// A pair's columns: `old`'s and `new`'s names, and the columns paired.
struct Columns<'c> {
    old: &'c Region,
    new: &'c Region,
    paired: Vec<(usize, usize)>,
}

impl Columns<'_> {
    fn by_old(&self, i: usize) -> Option<usize> {
        self.paired.iter().find(|(o, _)| *o == i).map(|(_, j)| *j)
    }

    /// A column named as either workbook names it: its offset in `old`, if paired.
    fn offset(&self, name: &str) -> Result<Option<usize>, SourceError> {
        let folded = casefold(name);
        if let Some(i) = self.old.columns.iter().position(|t| casefold(t) == folded) {
            return Ok(self.by_old(i).map(|_| i));
        }
        if let Some(j) = self.new.columns.iter().position(|t| casefold(t) == folded) {
            return Ok(self.paired.iter().find(|(_, n)| *n == j).map(|(o, _)| *o));
        }
        let both: Vec<&str> = self
            .old
            .columns
            .iter()
            .chain(&self.new.columns)
            .map(String::as_str)
            .collect();
        Err(SourceError::not_found(
            "column",
            format!(
                "no column {} in {} or {}",
                repr_str(name),
                self.old.whole_text(),
                self.new.whole_text()
            ),
            nearest(name, &both),
        ))
    }

    /// The key column's offset in `old`: named, declared, or the one both find.
    fn key(&self, (a, b): (&BookCall<'_>, &BookCall<'_>), key: Option<&str>) -> Result<usize, SourceError> {
        let key = key.or(self.old.key.as_deref()).or(self.new.key.as_deref());
        let names = || format!("{} and {}", self.old.whole_text(), self.new.whole_text());
        if let Some(key) = key {
            return self.offset(key)?.ok_or_else(|| {
                SourceError::region(
                    "no_key_column",
                    format!("key column {} is not in both {}", repr_str(key), names()),
                    self.paired
                        .iter()
                        .map(|(i, _)| name_at(&self.old.columns, *i))
                        .collect(),
                )
            });
        }
        let found_old = key_columns(a, self.old)?;
        let found_new = key_columns(b, self.new)?;
        let folded_new: HashSet<String> = found_new.iter().map(|n| casefold(n)).collect();
        let candidates: Vec<usize> = self
            .old
            .columns
            .iter()
            .enumerate()
            .filter(|(i, name)| {
                found_old.contains(name)
                    && self
                        .by_old(*i)
                        .is_some_and(|j| folded_new.contains(&casefold(&name_at(&self.new.columns, j))))
            })
            .map(|(i, _)| i)
            .collect();
        if let [only] = candidates[..] {
            return Ok(only);
        }
        let why = if candidates.is_empty() {
            "no column is".to_owned()
        } else {
            format!("{} columns are", candidates.len())
        };
        let mut options: Vec<String> = candidates.iter().map(|i| name_at(&self.old.columns, *i)).collect();
        if options.is_empty() {
            for name in found_old.into_iter().chain(found_new) {
                if !options.contains(&name) {
                    options.push(name);
                }
            }
        }
        Err(SourceError::region(
            "no_key_column",
            format!(
                "{} have no key column named, and {why} a key in both (unique, never blank, text or whole numbers); \
                 name one with key",
                names()
            ),
            options,
        ))
    }
}

/// The columns of `region` that can be its key (0.1's `key_columns`).
fn key_columns(call: &BookCall<'_>, region: &Region) -> Result<Vec<String>, SourceError> {
    read_region(call.tables(), region)?.key_candidates()
}

/// A data row as kept: its position (from 1) and its cells at the offsets read.
struct Kept {
    position: usize,
    cells: Vec<Map<String, Value>>,
}

/// Each data row of `region` with its cells at `offsets` (the key's first), in one pass over
/// the columns from the leftmost to the rightmost of them; and why cells of the first `width`,
/// those compared, are not calculated.
fn rows(
    call: &BookCall<'_>,
    region: &Region,
    (offsets, width): (&[usize], usize),
) -> Result<(Vec<Kept>, Uncalculated), ToolError> {
    let Some(data) = region.data() else {
        return Ok((Vec::new(), Uncalculated::default()));
    };
    let mut cells = read_region(call.tables(), region).map_err(|e| read_error(call, e))?;
    let (compared, others) = offsets.split_at(width.min(offsets.len()));
    served(call, &mut cells, compared.iter().copied())?;
    let uncalculated = cells.take_uncalculated();
    served(call, &mut cells, others.iter().copied())?;
    let left = offsets.iter().copied().min().unwrap_or(0);
    let right = offsets.iter().copied().max().unwrap_or(0);
    let window = pass_window(&cells, data, (left, right));
    let rows = (1..=region.rows())
        .map(|position| Kept {
            position,
            cells: offsets
                .iter()
                .map(|offset| {
                    let mut json = pass_value(call, &cells, (position, *offset), &window).json;
                    json.retain(|k, _| KEPT.contains(&k.as_str()));
                    json
                })
                .collect(),
        })
        .collect();
    Ok((rows, uncalculated))
}

fn t_of(cell: &Map<String, Value>) -> &str {
    cell.get("t").and_then(Value::as_str).unwrap_or_default()
}

fn flag(cell: &Map<String, Value>, name: &str) -> bool {
    cell.get(name).and_then(Value::as_bool) == Some(true)
}

/// A table's rows by key, each key's rows (indices into the rows) in order of first
/// appearance; the rows without a key, counted; whether a key cell holds a formula.
struct Keyed {
    order: Vec<String>,
    rows: HashMap<String, Vec<usize>>,
    unkeyed: Unkeyed,
    formulas: bool,
}

impl Keyed {
    fn of(rows: &[Kept], region: &Region) -> Keyed {
        let mut out = Keyed {
            order: Vec::new(),
            rows: HashMap::new(),
            unkeyed: Unkeyed::default(),
            formulas: false,
        };
        for (index, row) in rows.iter().enumerate() {
            let Some(cell) = row.cells.first() else { continue };
            out.formulas |= flag(cell, "formula");
            let Some(text) = key_text_of(t_of(cell), cell.get("v").unwrap_or(&Value::Null)) else {
                out.unkeyed.count += 1;
                if out.unkeyed.first.len() < FIRST_ADDRESSES {
                    out.unkeyed.first.push(at(region, row.position));
                }
                continue;
            };
            match out.rows.get_mut(&text) {
                Some(found) => found.push(index),
                None => {
                    out.order.push(text.clone());
                    out.rows.insert(text, vec![index]);
                }
            }
        }
        out
    }
}

/// A data row's address by position: `t:Products/#5`.
fn at(region: &Region, position: usize) -> String {
    region.at(Some(Row::Position(u32::try_from(position).unwrap_or(u32::MAX))), None)
}

/// A row's address by key, or with `column` a cell's: `t:Products/SKU-5/Price`.
fn by_key(region: &Region, key: &str, column: Option<&str>) -> String {
    region.at(
        Some(Row::Key(key.to_owned())),
        column.map(|c| Column::Name(c.to_owned())),
    )
}

/// Two values equal as Python's `==` compares them: numbers by value, lists item by item;
/// `rounded`: numbers by their 15 significant digits, those Excel shows, where one was
/// calculated here and may differ from Excel's in its last bits.
fn same_value(a: &Value, b: &Value, rounded: bool) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => match (x.as_i64(), y.as_i64()) {
            (Some(x), Some(y)) => x == y,
            _ if rounded => x.as_f64().map(digits) == y.as_f64().map(digits),
            _ => x.as_f64() == y.as_f64(),
        },
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(x, y)| same_value(x, y, rounded))
        }
        _ => a == b,
    }
}

/// `x` at the 15 significant digits Excel shows.
fn digits(x: f64) -> String {
    format!("{:.14e}", x + 0.0)
}

fn cache_of(cell: &Map<String, Value>) -> &str {
    cell.get("cache").and_then(Value::as_str).unwrap_or_default()
}

/// Whether two cells cannot be compared: one is a formula with no value, saved or calculated.
fn unknown(one: &Map<String, Value>, two: &Map<String, Value>) -> bool {
    [one, two].into_iter().any(|c| cache_of(c) == "absent")
}

/// How a paired row's cell changed, if it did.
fn cell_change(one: &Map<String, Value>, two: &Map<String, Value>) -> Option<&'static str> {
    let (t1, t2) = (t_of(one), t_of(two));
    if t1 == t2
        && same_value(
            one.get("v").unwrap_or(&Value::Null),
            two.get("v").unwrap_or(&Value::Null),
            [one, two].into_iter().any(|c| cache_of(c) == "calculated"),
        )
    {
        return None;
    }
    Some(if t1 == "blank" {
        "added"
    } else if t2 == "blank" {
        "removed"
    } else if t1 == t2 {
        "changed"
    } else {
        "type"
    })
}

/// A column's name by offset (empty past the last).
fn name_at(columns: &[String], offset: usize) -> String {
    columns.get(offset).cloned().unwrap_or_default()
}

/// One workbook's side of a pair: its region, its data rows as read and its rows by key.
struct Side<'r> {
    region: &'r Region,
    rows: Vec<Kept>,
    keyed: Keyed,
    uncalculated: Uncalculated,
}

impl<'r> Side<'r> {
    fn read(call: &BookCall<'_>, region: &'r Region, read: (&[usize], usize)) -> Result<Side<'r>, ToolError> {
        let (rows, uncalculated) = rows(call, region, read)?;
        let keyed = Keyed::of(&rows, region);
        Ok(Side {
            region,
            rows,
            keyed,
            uncalculated,
        })
    }

    /// The rows holding `key`, in order.
    fn holding(&self, key: &str) -> impl Iterator<Item = &Kept> {
        self.keyed
            .rows
            .get(key)
            .into_iter()
            .flatten()
            .filter_map(|r| self.rows.get(*r))
    }

    /// The first row holding `key`.
    fn first(&self, key: &str) -> Option<&Kept> {
        self.holding(key).next()
    }

    /// The rows holding `key`, by position.
    fn positions(&self, key: &str) -> Vec<String> {
        self.holding(key).map(|row| at(self.region, row.position)).collect()
    }

    /// Every keyed row.
    fn keyed_rows(&self) -> impl Iterator<Item = &Kept> {
        self.keyed.rows.values().flatten().filter_map(|r| self.rows.get(*r))
    }

    /// A row added or removed: its key, address by key, label and compared cells.
    fn change(&self, change: &'static str, key: &str, (width, label_at): (usize, Option<usize>)) -> Option<RowChange> {
        let row = self.first(key)?;
        Some(RowChange {
            change,
            key: key.to_owned(),
            at: by_key(self.region, key, None),
            label: label(&row.cells, label_at),
            cells: row.cells.iter().take(width).cloned().collect(),
        })
    }
}

/// Where the label column is among the cells read (the key's first): the first other column,
/// in the table's order, whose visible cells over both workbooks' keyed rows are mostly text.
fn label_column(read: &[usize], sides: [&Side<'_>; 2]) -> Option<usize> {
    let mut order: Vec<(usize, usize)> = read.iter().copied().enumerate().skip(1).collect();
    order.sort_by_key(|(_, offset)| *offset);
    order.into_iter().map(|(index, _)| index).find(|index| {
        let (mut text, mut other) = (0_usize, 0_usize);
        for cell in sides
            .iter()
            .flat_map(|s| s.keyed_rows())
            .filter_map(|row| row.cells.get(*index))
        {
            match t_of(cell) {
                _ if flag(cell, "hidden") => {}
                "blank" => {}
                "text" => text += 1,
                _ => other += 1,
            }
        }
        text > other
    })
}

/// A row's label: its text in the label column, visible and not empty, cut at
/// [`LABEL_CHARS`] characters with `…`.
fn label(cells: &[Map<String, Value>], index: Option<usize>) -> Option<String> {
    let cell = cells.get(index?)?;
    let text = cell.get("v").and_then(Value::as_str)?;
    if t_of(cell) != "text" || flag(cell, "hidden") || text.chars().all(ooxml_sheets::config::is_space) {
        return None;
    }
    if text.chars().count() <= LABEL_CHARS {
        return Some(text.to_owned());
    }
    Some(text.chars().take(LABEL_CHARS - 1).chain(['…']).collect())
}

/// The columns whose cells are compared, by offset in `old`: those named (by either
/// workbook's name, each once), else every paired column; never the key.
fn compared_columns(columns: &Columns<'_>, wanted: Option<&[String]>, key: usize) -> Result<Vec<usize>, SourceError> {
    let mut out: Vec<usize> = match wanted.filter(|c| !c.is_empty()) {
        Some(names) => {
            let mut out = Vec::new();
            for name in names {
                let Some(i) = columns.offset(name)? else {
                    let both: Vec<&str> = columns
                        .paired
                        .iter()
                        .filter_map(|(_, j)| columns.new.columns.get(*j).map(String::as_str))
                        .collect();
                    return Err(SourceError::not_found(
                        "column",
                        format!(
                            "column {} is not in both {} and {}",
                            repr_str(name),
                            columns.old.whole_text(),
                            columns.new.whole_text()
                        ),
                        nearest(name, &both),
                    ));
                };
                if !out.contains(&i) {
                    out.push(i);
                }
            }
            out
        }
        None => columns.paired.iter().map(|(i, _)| *i).collect(),
    };
    out.retain(|i| *i != key);
    Ok(out)
}

/// The keys two rows of one workbook share, in `a`'s order of first appearance, then `b`'s.
fn duplicates(old: &Side<'_>, new: &Side<'_>) -> Vec<DuplicateKey> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for text in old.keyed.order.iter().chain(&new.keyed.order) {
        if !seen.insert(text) {
            continue;
        }
        let many = |side: &Side<'_>| side.keyed.rows.get(text).is_some_and(|f| f.len() > 1);
        if many(old) || many(new) {
            out.push(DuplicateKey {
                key: text.clone(),
                a: old.positions(text),
                b: new.positions(text),
            });
        }
    }
    out
}

/// The rows of `b` paired by key with `a`'s, their cells compared: rows added, cells
/// changed, how many rows paired and how many of them unchanged.
struct Paired {
    added: Vec<RowChange>,
    changed: Vec<CellChange>,
    paired: usize,
    unchanged: usize,
    /// The cells not compared, a side without a value; and those compared by an old one.
    not_compared: usize,
    old_values: usize,
}

fn pair_rows(
    (old, new): (&Side<'_>, &Side<'_>),
    shared: &HashSet<&str>,
    titles: &[String],
    label_at: Option<usize>,
) -> Paired {
    let width = 1 + titles.len();
    let mut out = Paired {
        added: Vec::new(),
        changed: Vec::new(),
        paired: 0,
        unchanged: 0,
        not_compared: 0,
        old_values: 0,
    };
    for text in &new.keyed.order {
        if shared.contains(text.as_str()) {
            continue;
        }
        let (Some(row), earlier) = (new.first(text), old.first(text)) else {
            continue;
        };
        let Some(old_row) = earlier else {
            out.added.extend(new.change("added", text, (width, label_at)));
            continue;
        };
        out.paired += 1;
        let before = (out.changed.len(), out.not_compared);
        let row_label = label(&row.cells, label_at);
        let cells = old_row.cells.iter().zip(&row.cells).skip(1).take(width - 1);
        for ((one, two), title) in cells.zip(titles) {
            if unknown(one, two) {
                out.not_compared += 1;
                continue;
            }
            if [one, two].into_iter().any(|c| cache_of(c) == "invalidated") {
                out.old_values += 1;
            }
            let Some(change) = cell_change(one, two) else { continue };
            out.changed.push(CellChange {
                change,
                key: text.clone(),
                column: title.clone(),
                at: by_key(new.region, text, Some(title)),
                label: row_label.clone(),
                a: one.clone(),
                b: two.clone(),
            });
        }
        if (out.changed.len(), out.not_compared) == before {
            out.unchanged += 1;
        }
    }
    out
}

/// One pair compared (0.1's `_table`).
fn table(
    (a, old): (&BookCall<'_>, &Region),
    (b, new): (&BookCall<'_>, &Region),
    asked: &Asked<'_>,
) -> Result<TableDiff, ToolError> {
    let (paired, column_changes) = match_columns(&old.columns, &new.columns);
    let columns = Columns { old, new, paired };
    let refused = |e: SourceError| read_error(a, e);
    let key_offset = columns.key((a, b), asked.key).map_err(refused)?;
    let compared = compared_columns(&columns, asked.columns, key_offset).map_err(refused)?;
    // The label column's candidates are read too: every paired column but the key.
    let width = 1 + compared.len();
    let mut read = vec![key_offset];
    read.extend(&compared);
    read.extend(
        columns
            .paired
            .iter()
            .map(|(i, _)| *i)
            .filter(|i| *i != key_offset && !compared.contains(i)),
    );
    let by_old = |i: usize| columns.by_old(i).unwrap_or(i);
    let side_old = Side::read(a, old, (&read, width))?;
    let side_new = {
        let read: Vec<usize> = read.iter().map(|o| by_old(*o)).collect();
        Side::read(b, new, (&read, width))?
    };
    let label_at = label_column(&read, [&side_old, &side_new]);
    let duplicates = duplicates(&side_old, &side_new);
    let shared: HashSet<&str> = duplicates.iter().map(|d| d.key.as_str()).collect();
    let titles: Vec<String> = compared.iter().map(|i| name_at(&new.columns, by_old(*i))).collect();
    let pairs = pair_rows((&side_old, &side_new), &shared, &titles, label_at);
    let removed = side_old
        .keyed
        .order
        .iter()
        .filter(|text| !shared.contains(text.as_str()) && !side_new.keyed.rows.contains_key(*text))
        .filter_map(|text| side_old.change("removed", text, (width, label_at)))
        .collect();
    Ok(TableDiff {
        a: old.whole_text(),
        b: new.whole_text(),
        range_a: old.whereabouts(),
        range_b: new.whereabouts(),
        key: name_at(&old.columns, key_offset),
        rows: (old.rows(), new.rows()),
        paired: pairs.paired,
        not_compared: pairs.not_compared,
        old_values: pairs.old_values,
        uncalculated: (side_old.uncalculated, side_new.uncalculated),
        unchanged: pairs.unchanged,
        columns: column_changes,
        duplicates,
        unkeyed: (side_old.keyed.unkeyed, side_new.keyed.unkeyed),
        added: pairs.added,
        removed,
        changed: pairs.changed,
        compared: titles,
        label: label_at
            .and_then(|i| read.get(i))
            .map(|o| name_at(&new.columns, by_old(*o))),
        formula_key: side_old.keyed.formulas || side_new.keyed.formulas,
    })
}

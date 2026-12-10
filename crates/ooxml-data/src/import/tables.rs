//! An export's tables and their columns, and the rows a JSON record makes in them.
//!
//! A record is one row of the root table. Its nested objects are dotted columns
//! (`{"a": {"b": 1}}` is `a.b`). Each array is a child table named by its path
//! (`root.a.list`), with a row per item, linked to its parent's row by its key columns
//! (`#parent`, the parent's row from 0; `#item`, the item's place from 0); the parent has
//! the array's count column (`a.list#items`: the items, 0 for an empty array, blank where
//! it is missing or null). An item that is an object is that row's dotted columns; one that
//! is a scalar is its `value` column; one that is an array is the grandchild table
//! `<child>.value`, counted in `value#items`. Arrays are always tables and scalars always
//! columns, so a path that is an array in one record and a scalar in another has both: the
//! column `a.b` and the table `root.a.b`. Null, a missing key and `""` are blank.

use super::infer::Cell;
use super::{limit_at, Sink};
use crate::format::{ITEM, ITEMS_SUFFIX, PARENT, ROOT};
use crate::{DataError, Limits, Location};
use serde_json::{Map, Value};
use std::collections::HashMap;

/// What a column the importer makes is for: [`crate::format::FIELD_ROLE`]'s values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Role {
    /// A child's parent row.
    Parent,
    /// A child's item place.
    Item,
    /// An array path's item count.
    Count,
}

impl Role {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Role::Parent => "parent",
            Role::Item => "item",
            Role::Count => "count",
        }
    }
}

/// One table's columns: their names, the header each was written with where the name
/// differs, the column of each path, and the role of each column the importer makes.
#[derive(Default)]
pub(crate) struct Columns {
    pub(crate) names: Vec<String>,
    pub(crate) headers: Vec<Option<String>>,
    pub(crate) roles: Vec<Option<Role>>,
    by_path: HashMap<String, usize>,
}

impl Columns {
    /// Adds a column for `header`, named `column N` when it is empty and `header (2)`, ...
    /// when it is taken; its index.
    pub(crate) fn add(&mut self, header: &str, role: Option<Role>) -> usize {
        let k = self.names.len();
        let base = if header.is_empty() {
            format!("column {}", k + 1)
        } else {
            header.to_owned()
        };
        let mut name = base.clone();
        let mut n = 1;
        while self.by_path.contains_key(&name) {
            n += 1;
            name = format!("{base} ({n})");
        }
        self.headers.push((name != header).then(|| header.to_owned()));
        self.by_path.insert(name.clone(), k);
        self.names.push(name);
        self.roles.push(role);
        k
    }
}

/// One table.
pub(crate) struct Table {
    pub(crate) name: String,
    pub(crate) parent: Option<usize>,
    pub(crate) depth: u64,
    pub(crate) columns: Columns,
    /// The child table of each array path.
    children: HashMap<String, usize>,
}

/// An export's tables, the root first and each parent before its children, and the rows
/// each has been given in the current pass.
pub(crate) struct Tables {
    pub(crate) list: Vec<Table>,
    /// The columns of all tables but the key columns, against `max_columns`.
    data_columns: u64,
    /// The second pass: no table or column is added.
    pub(crate) frozen: bool,
    rows: Vec<u64>,
}

impl Default for Tables {
    fn default() -> Self {
        Self {
            list: vec![Table {
                name: ROOT.to_owned(),
                parent: None,
                depth: 0,
                columns: Columns::default(),
                children: HashMap::new(),
            }],
            data_columns: 0,
            frozen: false,
            rows: Vec::new(),
        }
    }
}

/// A record being made into rows: where it is, the limits, the sink.
struct Record<'s, 'l> {
    at: &'s Location,
    limits: &'l Limits,
    sink: &'s mut dyn Sink,
}

/// One row being filled.
struct Row<'v> {
    cells: Vec<Cell<'v>>,
    set: Vec<bool>,
}

impl Tables {
    /// The rows given so far are forgotten: a pass begins.
    pub(crate) fn begin_pass(&mut self) {
        self.rows.clear();
    }

    /// The root's column names.
    pub(crate) fn root_names(&self) -> &[String] {
        self.list.first().map_or(&[], |root| root.columns.names.as_slice())
    }

    /// Adds a root column of a delimited export's header.
    pub(crate) fn add_root_column(&mut self, header: &str) {
        if let Some(root) = self.list.first_mut() {
            self.data_columns += 1;
            root.columns.add(header, None);
        }
    }

    /// The root's next row of a delimited export.
    pub(crate) fn root_row(&mut self, at: &Location, cells: &[Cell<'_>], sink: &mut dyn Sink) -> Result<(), DataError> {
        self.next_row(0);
        sink.row(0, self, at, cells)
    }

    /// The row number the table `t` gives next, counted.
    fn next_row(&mut self, t: usize) -> u64 {
        if self.rows.len() <= t {
            self.rows.resize(t + 1, 0);
        }
        let row = self.rows.get_mut(t).map_or(0, |n| {
            *n += 1;
            *n - 1
        });
        row
    }

    /// The rows of the JSON record `value` (an object): the root's row, then its arrays'.
    pub(crate) fn json_record(
        &mut self,
        value: &Value,
        at: &Location,
        limits: &Limits,
        sink: &mut dyn Sink,
    ) -> Result<(), DataError> {
        let Value::Object(_) = value else {
            let kind = match value {
                Value::Array(_) => "an array",
                Value::String(_) => "a string",
                Value::Number(_) => "a number",
                Value::Bool(_) => "a boolean",
                _ => "null",
            };
            let why = format!(
                "this record is {kind}, not an object: a JSON export is an array of objects, or one object per line"
            );
            return Err(DataError::malformed(at.clone(), why));
        };
        let mut record = Record { at, limits, sink };
        self.emit(0, None, value, &mut record)
    }

    /// The row of `value` in the table `t` (with its key, for a child), then the rows of
    /// its arrays in their tables.
    fn emit(
        &mut self,
        t: usize,
        key: Option<(u64, u64)>,
        value: &Value,
        record: &mut Record<'_, '_>,
    ) -> Result<(), DataError> {
        let width = self.list.get(t).map_or(0, |table| table.columns.names.len());
        let mut row = Row {
            cells: vec![Cell::Blank; width],
            set: vec![false; width],
        };
        if let Some((parent, item)) = key {
            // The key columns are a child's first two (`table`).
            for (k, n) in [parent, item].into_iter().enumerate() {
                if let (Some(cell), Some(set)) = (row.cells.get_mut(k), row.set.get_mut(k)) {
                    (*cell, *set) = (Cell::Int(i64::try_from(n).unwrap_or(i64::MAX)), true);
                }
            }
        }
        let mut arrays = Vec::new();
        let mut path = String::new();
        match value {
            Value::Object(map) => self.flatten(t, map, &mut path, &mut row, &mut arrays, record)?,
            Value::Array(items) => {
                path.push_str("value");
                self.array(t, &mut path, items, &mut row, &mut arrays, record)?;
            }
            scalar => self.put(t, "value", scalar_cell(scalar), None, &mut row, record)?,
        }
        let number = self.next_row(t);
        record.sink.row(t, self, record.at, &row.cells)?;
        for (child, items) in arrays {
            for (item, value) in items.iter().enumerate() {
                self.emit(child, Some((number, item as u64)), value, record)?;
            }
        }
        Ok(())
    }

    /// The fields of `map` (at `path`) into `row` of the table `t`; its arrays into `arrays`.
    fn flatten<'v>(
        &mut self,
        t: usize,
        map: &'v Map<String, Value>,
        path: &mut String,
        row: &mut Row<'v>,
        arrays: &mut Vec<(usize, &'v Vec<Value>)>,
        record: &mut Record<'_, '_>,
    ) -> Result<(), DataError> {
        for (key, value) in map {
            let len = path.len();
            if !path.is_empty() {
                path.push('.');
            }
            path.push_str(key);
            match value {
                Value::Object(inner) => self.flatten(t, inner, path, row, arrays, record)?,
                Value::Array(items) => self.array(t, path, items, row, arrays, record)?,
                scalar => self.put(t, path, scalar_cell(scalar), None, row, record)?,
            }
            path.truncate(len);
        }
        Ok(())
    }

    /// The array `items` at `path` in the table `t`: its count into `row`, its child table
    /// (added if new) and items into `arrays`.
    fn array<'v>(
        &mut self,
        t: usize,
        path: &mut String,
        items: &'v Vec<Value>,
        row: &mut Row<'_>,
        arrays: &mut Vec<(usize, &'v Vec<Value>)>,
        record: &mut Record<'_, '_>,
    ) -> Result<(), DataError> {
        let child = self.table(t, path, record)?;
        let len = path.len();
        path.push_str(ITEMS_SUFFIX);
        let count = Cell::Int(i64::try_from(items.len()).unwrap_or(i64::MAX));
        let counted = self.put(t, path, count, Some(Role::Count), row, record);
        path.truncate(len);
        counted?;
        arrays.push((child, items));
        Ok(())
    }

    /// `cell` into `row`, in the column of `path` of the table `t` (added if new), which must
    /// be a column of `role` (none: the export's values).
    fn put<'v>(
        &mut self,
        t: usize,
        path: &str,
        cell: Cell<'v>,
        role: Option<Role>,
        row: &mut Row<'v>,
        record: &mut Record<'_, '_>,
    ) -> Result<(), DataError> {
        let frozen = self.frozen;
        let table = self
            .list
            .get_mut(t)
            .ok_or_else(|| DataError::Invalid(format!("no table {t}")))?;
        // Where, made only for a refusal.
        let here = |column: Option<usize>, table: &Table| {
            let mut at = record.at.clone();
            (at.column, at.name) = (column.map(|k| k + 1), Some(path.to_owned()));
            at.table = (t > 0).then(|| table.name.clone());
            at
        };
        let k = match table.columns.by_path.get(path) {
            Some(&k) => k,
            None if frozen => return Err(DataError::Invalid("the export changed while it was imported".into())),
            None => {
                let found = self.data_columns + 1;
                if found > record.limits.max_columns {
                    return Err(limit_at(
                        "max_columns",
                        record.limits.max_columns,
                        found,
                        here(None, table),
                    ));
                }
                self.data_columns = found;
                table.columns.add(path, role)
            }
        };
        if table.columns.roles.get(k).copied().flatten() != role {
            let why = format!(
                "the key {path:?} names a column the import makes: {PARENT} and {ITEM} link a child table's \
                 rows, a name ending in {ITEMS_SUFFIX} counts an array's items, and an array's scalar items \
                 are its `value`"
            );
            return Err(DataError::malformed(here(Some(k), table), why));
        }
        if k >= row.cells.len() {
            row.cells.resize(k + 1, Cell::Blank);
            row.set.resize(k + 1, false);
        }
        if row.set.get(k).copied().unwrap_or(false) {
            let why = "two values for one column: a key with a dot names the same column as the nested keys it spells";
            return Err(DataError::malformed(here(Some(k), table), why));
        }
        if let (Some(slot), Some(flag)) = (row.cells.get_mut(k), row.set.get_mut(k)) {
            (*slot, *flag) = (cell, true);
        }
        Ok(())
    }

    /// The child table of the array at `path` in the table `t`, added if new.
    fn table(&mut self, t: usize, path: &str, record: &Record<'_, '_>) -> Result<usize, DataError> {
        let parent = self
            .list
            .get(t)
            .ok_or_else(|| DataError::Invalid(format!("no table {t}")))?;
        if let Some(&child) = parent.children.get(path) {
            return Ok(child);
        }
        let (name, depth) = (format!("{}.{path}", parent.name), parent.depth + 1);
        if self.frozen {
            return Err(DataError::Invalid("the export changed while it was imported".into()));
        }
        let mut at = record.at.clone();
        at.table = Some(name.clone());
        let limits = record.limits;
        if depth > limits.max_depth {
            return Err(limit_at("max_depth", limits.max_depth, depth, at));
        }
        let found = self.list.len() as u64 + 1;
        if found > limits.max_tables {
            return Err(limit_at("max_tables", limits.max_tables, found, at));
        }
        let mut columns = Columns::default();
        columns.add(PARENT, Some(Role::Parent));
        columns.add(ITEM, Some(Role::Item));
        self.list.push(Table {
            name,
            parent: Some(t),
            depth,
            columns,
            children: HashMap::new(),
        });
        let child = self.list.len() - 1;
        if let Some(parent) = self.list.get_mut(t) {
            parent.children.insert(path.to_owned(), child);
        }
        Ok(child)
    }
}

/// A JSON scalar's cell (an object or an array is never one).
fn scalar_cell(value: &Value) -> Cell<'_> {
    match value {
        Value::String(text) if text.is_empty() => Cell::Blank,
        Value::String(text) => Cell::Str(text),
        Value::Bool(b) => Cell::Bool(*b),
        Value::Number(n) => Cell::Num(n),
        Value::Null | Value::Array(_) | Value::Object(_) => Cell::Blank,
    }
}

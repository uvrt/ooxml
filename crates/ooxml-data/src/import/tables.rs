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
//!
//! A delimited export's column whose cells are all JSON objects or arrays ([`super::cells`])
//! is expanded the same way, with its name as the path: `props` holding `{"a": 1}` is the
//! column `props.a`, `tags` holding `[1, 2]` is the table `root.tags` and the count column
//! `tags#items`. The column itself is kept, as text, in its place, the columns its JSON
//! makes after it; the export's other columns are kept as they are.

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

    /// Adds the column `name`, as it is (`header`: as the export wrote it): its index, or
    /// the index of the column that has the name already.
    fn push(&mut self, name: &str, header: Option<String>, role: Option<Role>) -> Result<usize, usize> {
        let k = self.names.len();
        if let Some(&other) = self.by_path.get(name) {
            return Err(other);
        }
        self.by_path.insert(name.to_owned(), k);
        self.names.push(name.to_owned());
        self.headers.push(header);
        self.roles.push(role);
        Ok(k)
    }
}

/// A root column `name` of an expanded delimited export added (`added`), or refused for a
/// name the root's column `other` has: where. The new column came from the export's column
/// `k` (expanded when `json`), and each root column so far from the export's column `from`.
fn collided(
    added: Result<usize, usize>,
    name: &str,
    (k, json): (usize, bool),
    from: &[usize],
    names: &[String],
) -> Result<(), DataError> {
    let Err(other) = added else { return Ok(()) };
    let first = from.get(other).copied().unwrap_or(k);
    // The refusal is the expanded column's: the new one, or else the one before it.
    let (expanded, other) = if json { (k, first) } else { (first, k) };
    let named = |k: usize| names.get(k).map_or("", String::as_str);
    let why = format!(
        "the JSON in this column makes the column {name:?}, which the column {:?} (column {}) is or makes \
         too: rename one of them in the export",
        named(other),
        other + 1
    );
    let at = Location {
        column: Some(expanded + 1),
        name: Some(named(expanded).to_owned()),
        ..Location::default()
    };
    Err(DataError::malformed(at, why))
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

/// Where a delimited export's column goes, once one of its columns is expanded.
enum CsvColumn {
    /// Kept: the root's column.
    Plain(usize),
    /// Expanded: kept as text in the root's column `text`, and its JSON cells flattened
    /// under its name.
    Json { name: String, text: usize },
}

/// Where a root column of an expanded delimited export comes from: a column of the export
/// (from 0), or the root column of the `n`th expansion.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Source {
    Plain(usize),
    Json(usize, usize),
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
    /// A delimited export with expanded columns: where each of its columns goes (empty: its
    /// columns are the root's).
    csv: Vec<CsvColumn>,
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
            csv: Vec::new(),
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

    /// The fields a record of a delimited export has: its header's.
    pub(crate) fn csv_width(&self) -> usize {
        match self.csv.len() {
            0 => self.root_names().len(),
            n => n,
        }
    }

    /// The delimited export's expanded columns: each one's place (from 1) and name.
    pub(crate) fn expanded(&self) -> Vec<(usize, String)> {
        let json = self.csv.iter().enumerate();
        json.filter_map(|(k, column)| match column {
            CsvColumn::Json { name, .. } => Some((k + 1, name.clone())),
            CsvColumn::Plain(_) => None,
        })
        .collect()
    }

    /// The root's columns that keep an expanded column's text.
    pub(crate) fn json_text_columns(&self) -> Vec<usize> {
        let json = self.csv.iter();
        json.filter_map(|column| match column {
            CsvColumn::Json { text, .. } => Some(*text),
            CsvColumn::Plain(_) => None,
        })
        .collect()
    }

    /// The root's next row of a delimited export (with its expanded columns' rows).
    pub(crate) fn root_row(
        &mut self,
        at: &Location,
        cells: &[Cell<'_>],
        limits: &Limits,
        sink: &mut dyn Sink,
    ) -> Result<(), DataError> {
        if self.csv.is_empty() {
            self.next_row(0);
            return sink.row(0, self, at, cells);
        }
        let changed = || DataError::Invalid("the export changed while it was imported".into());
        let mut values = Vec::new();
        for (k, (column, cell)) in self.csv.iter().zip(cells).enumerate() {
            if let (CsvColumn::Json { .. }, Cell::Raw(text)) = (column, cell) {
                if !text.is_empty() {
                    values.push((k, serde_json::from_str::<Value>(text).map_err(|_| changed())?));
                }
            }
        }
        let width = self.root_names().len();
        let mut row = Row {
            cells: vec![Cell::Blank; width],
            set: vec![false; width],
        };
        for (column, cell) in self.csv.iter().zip(cells) {
            let (CsvColumn::Plain(k) | CsvColumn::Json { text: k, .. }) = column;
            if let (Some(slot), Some(set)) = (row.cells.get_mut(*k), row.set.get_mut(*k)) {
                (*slot, *set) = (cell.clone(), true);
            }
        }
        let number = self.next_row(0);
        let mut record = Record { at, limits, sink };
        let mut path = String::new();
        for (k, value) in &values {
            path.clear();
            if let Some(CsvColumn::Json { name, .. }) = self.csv.get(*k) {
                path.push_str(name);
            }
            self.value(0, &mut path, value, &mut row, number, &mut record)?;
        }
        record.sink.row(0, self, at, &row.cells)
    }

    /// A delimited export's JSON cell `value` (an object or an array), as the root's row of
    /// a column `name` would expand it: the rows of the tables of the column alone.
    pub(crate) fn json_cell(
        &mut self,
        name: &str,
        value: &Value,
        at: &Location,
        limits: &Limits,
        sink: &mut dyn Sink,
    ) -> Result<(), DataError> {
        let width = self.root_names().len();
        let mut row = Row {
            cells: vec![Cell::Blank; width],
            set: vec![false; width],
        };
        let number = self.next_row(0);
        let mut record = Record { at, limits, sink };
        let mut path = name.to_owned();
        self.value(0, &mut path, value, &mut row, number, &mut record)?;
        record.sink.row(0, self, at, &row.cells)
    }

    /// The root's columns as `subs` expand the delimited export's columns (each one's place
    /// from 0, and the tables its JSON cells made alone): each kept, the columns its JSON
    /// makes after it, and their tables added after the root's: where each root column comes
    /// from. An expanded name that another
    /// column has, or an export past `max_columns` or `max_tables` with them, is refused,
    /// with where.
    pub(crate) fn expand(&mut self, subs: Vec<(usize, Tables)>, limits: &Limits) -> Result<Vec<Source>, DataError> {
        let old = match self.list.first_mut() {
            Some(root) => std::mem::take(&mut root.columns),
            None => return Err(DataError::Invalid("no root table".into())),
        };
        let mut columns = Columns::default();
        let mut children = HashMap::new();
        let (mut sources, mut csv, mut from) = (Vec::new(), Vec::new(), Vec::new());
        // Every column of the export counts one, and an expanded one its JSON's too.
        let (mut data_columns, mut tables) = (old.names.len() as u64, 1u64);
        let mut subs = subs.into_iter().enumerate().peekable();
        for (k, name) in old.names.iter().enumerate() {
            let Some((n, (_, sub))) = subs.next_if(|(_, (place, _))| *place == k) else {
                csv.push(CsvColumn::Plain(columns.names.len()));
                let header = old.headers.get(k).cloned().flatten();
                collided(columns.push(name, header, None), name, (k, false), &from, &old.names)?;
                sources.push(Source::Plain(k));
                from.push(k);
                continue;
            };
            let at = Location {
                column: Some(k + 1),
                name: Some(name.clone()),
                ..Location::default()
            };
            // The column itself, as text, then the columns its JSON makes.
            let text = columns.names.len();
            csv.push(CsvColumn::Json {
                name: name.clone(),
                text,
            });
            let header = old.headers.get(k).cloned().flatten();
            collided(columns.push(name, header, None), name, (k, false), &from, &old.names)?;
            sources.push(Source::Plain(k));
            from.push(k);
            let mut list = sub.list.into_iter();
            let Some(sub_root) = list.next() else {
                return Err(DataError::Invalid("an expansion with no root".into()));
            };
            let sub_columns = &sub_root.columns;
            for (j, (column, role)) in sub_columns.names.iter().zip(&sub_columns.roles).enumerate() {
                collided(columns.push(column, None, *role), column, (k, true), &from, &old.names)?;
                sources.push(Source::Json(n, j));
                from.push(k);
            }
            // Its tables are named by the column's own path: only another expanded column's
            // can have their names.
            let base = self.list.len() - 1;
            let place = |t: usize| if t == 0 { 0 } else { base + t };
            for table in list {
                if self.list.iter().any(|t| t.name == table.name) {
                    let why = format!(
                        "the JSON in this column makes the table {:?}, which the JSON of an expanded column \
                         before it makes too: rename one of the columns in the export",
                        table.name
                    );
                    return Err(DataError::malformed(at, why));
                }
                self.list.push(Table {
                    parent: table.parent.map(place),
                    children: table.children.into_iter().map(|(p, c)| (p, place(c))).collect(),
                    ..table
                });
                tables += 1;
            }
            children.extend(sub_root.children.into_iter().map(|(p, c)| (p, place(c))));
            data_columns += sub.data_columns;
            if data_columns > limits.max_columns {
                return Err(super::limit_at("max_columns", limits.max_columns, data_columns, at));
            }
            if tables > limits.max_tables {
                return Err(super::limit_at("max_tables", limits.max_tables, tables, at));
            }
        }
        if let Some(root) = self.list.first_mut() {
            (root.columns, root.children) = (columns, children);
        }
        (self.data_columns, self.csv) = (data_columns, csv);
        Ok(sources)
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

    /// The rows of the JSON record `value` (an object): its arrays' rows, then the root's.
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

    /// The row of `value` in the table `t` (with its key, for a child), after the rows of
    /// its arrays in their tables: its row's number is taken first, so its items link to it,
    /// and its row is handed on last. A table is never its own descendant, so each table's
    /// rows are handed on in their numbers' order.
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
        let number = self.next_row(t);
        let mut path = String::new();
        if !matches!(value, Value::Object(_)) {
            path.push_str("value");
        }
        self.value(t, &mut path, value, &mut row, number, record)?;
        record.sink.row(t, self, record.at, &row.cells)
    }

    /// A JSON record read member by member ([`super::json::objects`]) begins: its root row's
    /// number.
    pub(crate) fn object_begin(&mut self) -> u64 {
        self.next_row(0)
    }

    /// The record's array at `path` begins: its child table of the root (added if new).
    pub(crate) fn object_array(&mut self, path: &str, at: &Location, limits: &Limits) -> Result<usize, DataError> {
        self.table(0, path, at, limits)
    }

    /// The `item`th item (from 0) of an array of the record (root row `number`): its rows in
    /// the table `child`.
    pub(crate) fn object_item(
        &mut self,
        child: usize,
        (number, item): (u64, u64),
        value: &Value,
        at: &Location,
        limits: &Limits,
        sink: &mut dyn Sink,
    ) -> Result<(), DataError> {
        let mut record = Record { at, limits, sink };
        self.emit(child, Some((number, item)), value, &mut record)
    }

    /// The record ends: its root row of its `members` (each one's path and scalar value or
    /// array's count, in the record's order) handed on.
    pub(crate) fn object_end(
        &mut self,
        members: &[(String, Member)],
        at: &Location,
        limits: &Limits,
        sink: &mut dyn Sink,
    ) -> Result<(), DataError> {
        let width = self.list.first().map_or(0, |table| table.columns.names.len());
        let mut row = Row {
            cells: vec![Cell::Blank; width],
            set: vec![false; width],
        };
        let mut record = Record { at, limits, sink };
        let mut path = String::new();
        for (name, member) in members {
            path.clear();
            path.push_str(name);
            match member {
                Member::Scalar(value) => self.put(0, &path, scalar_cell(value), None, &mut row, &mut record)?,
                Member::Count(n) => self.count(0, &mut path, *n, &mut row, &mut record)?,
            }
        }
        record.sink.row(0, self, at, &row.cells)
    }

    /// `value` at `path` into `row` (numbered `number`) of the table `t`: an object's fields,
    /// an array's count (its items' rows handed on), or a scalar.
    fn value<'v>(
        &mut self,
        t: usize,
        path: &mut String,
        value: &'v Value,
        row: &mut Row<'v>,
        number: u64,
        record: &mut Record<'_, '_>,
    ) -> Result<(), DataError> {
        match value {
            Value::Object(map) => self.flatten(t, map, path, row, number, record),
            Value::Array(items) => self.array(t, path, items, row, number, record),
            scalar => self.put(t, path, scalar_cell(scalar), None, row, record),
        }
    }

    /// The fields of `map` (at `path`) into `row` (numbered `number`) of the table `t`.
    fn flatten<'v>(
        &mut self,
        t: usize,
        map: &'v Map<String, Value>,
        path: &mut String,
        row: &mut Row<'v>,
        number: u64,
        record: &mut Record<'_, '_>,
    ) -> Result<(), DataError> {
        for (key, value) in map {
            let len = path.len();
            if !path.is_empty() {
                path.push('.');
            }
            path.push_str(key);
            self.value(t, path, value, row, number, record)?;
            path.truncate(len);
        }
        Ok(())
    }

    /// The array `items` at `path` in the table `t`: its count into `row` (numbered
    /// `number`), its items' rows handed on in its child table (added if new).
    fn array(
        &mut self,
        t: usize,
        path: &mut String,
        items: &[Value],
        row: &mut Row<'_>,
        number: u64,
        record: &mut Record<'_, '_>,
    ) -> Result<(), DataError> {
        let child = self.table(t, path, record.at, record.limits)?;
        self.count(t, path, items.len() as u64, row, record)?;
        for (item, value) in items.iter().enumerate() {
            self.emit(child, Some((number, item as u64)), value, record)?;
        }
        Ok(())
    }

    /// The count `n` of the array at `path` into `row` of the table `t`.
    fn count(
        &mut self,
        t: usize,
        path: &mut String,
        n: u64,
        row: &mut Row<'_>,
        record: &mut Record<'_, '_>,
    ) -> Result<(), DataError> {
        let len = path.len();
        path.push_str(ITEMS_SUFFIX);
        let count = Cell::Int(i64::try_from(n).unwrap_or(i64::MAX));
        let counted = self.put(t, path, count, Some(Role::Count), row, record);
        path.truncate(len);
        counted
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
    fn table(&mut self, t: usize, path: &str, at: &Location, limits: &Limits) -> Result<usize, DataError> {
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
        let mut at = at.clone();
        at.table = Some(name.clone());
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

/// A member of a JSON record read member by member: a scalar, or an array's count.
pub(crate) enum Member {
    Scalar(Value),
    Count(u64),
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

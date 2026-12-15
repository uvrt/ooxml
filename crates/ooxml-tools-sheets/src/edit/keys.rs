//! Owns: the cells `xlsx_set_cells` names by key, as xlsx-agent 0.1.43's `edit/keys.py`
//! finds them: `t:stock/Kettle/Quantity`, the row whose key cell holds the key now
//! ([`Keys::resolve`]), and new rows in a declared table's capacity, each in the free row
//! the call names for its key (`row` on an item: [`Keys::allocations`], [`Keys::assign`]).
//!
//! By key, never by place: a row by position, a key set, a range or a whole row or column
//! is refused (`positional`); the table needs a key column declared (`no_key_column`) of
//! values, not formulas (`formula_key`); a key two rows share (`duplicate_key`), a column
//! derived from another (`derived_column`) and a key no row has (`missing_key`, unless the
//! call allocates it a row) refuse. A row allocated is refused, before anything is written,
//! when the table has no capacity (`no_capacity`) or it is used up (`capacity_full`), when
//! it is outside the capacity (`not_capacity`), a data row (`data_row`), not empty
//! (`not_free`), named twice (`allocated_twice`), past a blank row (`capacity_gap`), or when
//! its key is a row's already (`existing_key`). A key is cell content: a refusal names such
//! an item by its place in the call (`cells[3]`, `allocate[0]`), never by its key.
//!
//! The tool never asks for the next free row (0.1's `new_rows=True`, a Python convenience):
//! every new row is one the call names.
//!
//! Must not: write a cell, or name a key or a value in a refusal.

use super::{Head, Refusals};
use ooxml_base::pyfmt::repr_str;
use ooxml_sheets::address::{Column, Row, Selection, TableAddress};
use ooxml_sheets::book::SheetEntry;
use ooxml_sheets::cells::ValueType;
use ooxml_sheets::source::{key_text, read_region, Capacity, Region, SourceError, SourceErrorKind};
use ooxml_sheets::{Area, Cell, WorkbookWriter};
use ooxml_tools::ToolError;
use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};

/// A table and a key in it: `(t:stock, Lamp)`.
pub(crate) type TableKey = (String, String);

/// A cell named by key and found: its sheet and cell.
pub(crate) struct Found<'h> {
    pub(crate) sheet: &'h SheetEntry,
    pub(crate) cell: Cell,
}

/// A cell named by a key no row has, which the call allocates a row: its table, the key
/// and the column's position.
pub(crate) struct NewCell {
    pub(crate) table: String,
    pub(crate) key: String,
    pub(crate) column: usize,
}

/// What a value by key names.
pub(crate) enum Resolved<'h> {
    Found(Found<'h>),
    New(NewCell),
}

/// A row the call allocates (`row` on an item): its table's row address by key and the
/// sheet row, with its place among the rows allocated.
#[derive(Debug, Clone)]
pub(crate) struct Allocate {
    pub(crate) address: TableAddress,
    pub(crate) key: String,
    pub(crate) row: i64,
}

/// A row allocated, read: its table, the key, the sheet row and its place in the call.
pub(crate) struct Allocation {
    table: String,
    pub(crate) key: String,
    row: u32,
    pub(crate) shown: String,
}

impl Allocation {
    pub(crate) fn table_key(&self) -> TableKey {
        (self.table.clone(), self.key.clone())
    }
}

/// Why each table and key allocated gets no row: a refusal's code and detail.
pub(crate) type Refused = HashMap<TableKey, (&'static str, String)>;

/// The rows allocations give out, by table and key, and those refused.
pub(crate) type Assigned<'h> = (HashMap<TableKey, NewRow<'h>>, Refused);

/// A new row given out: its sheet, row, key cell's column and the key as the cell holds it.
pub(crate) struct NewRow<'h> {
    pub(crate) sheet: &'h SheetEntry,
    pub(crate) row: u32,
    pub(crate) key_column: u32,
    /// The key as a whole number, where it is one's digits and every key cell holds a number.
    pub(crate) number: Option<f64>,
    /// The sheet column of each of the table's own columns.
    pub(crate) columns: Vec<u32>,
}

/// One table's key column, read once per call.
struct KeyColumn {
    first: HashMap<String, usize>,
    duplicates: HashSet<String>,
    formulas: usize,
    /// Every key cell holds a number.
    numbers: bool,
}

/// The tables a call names by key, each found and its key column read once.
pub(crate) struct Keys<'h, 'a> {
    head: &'a Head<'h>,
    regions: HashMap<String, Region>,
    columns: HashMap<String, Option<KeyColumn>>,
}

/// Why a table or column named by key is no address (0.1's `NameNotFound`/`RegionError`).
fn lookup_refusal(error: &SourceError, not_found: &str) -> Result<String, ToolError> {
    match &error.kind {
        SourceErrorKind::NotFound { .. } => Ok(not_found.to_owned()),
        SourceErrorKind::Region(code) => Ok((*code).to_owned()),
        _ => Err(ToolError::internal(error.message.clone(), WHERE)),
    }
}

const WHERE: &str = "tools-sheets:set_cells keys";

/// Whether `address` names a table's cell (`t:...`) rather than a sheet's.
pub(crate) fn is_keyed(address: &str) -> bool {
    address
        .trim_start_matches(ooxml_base::pystr::py_space)
        .starts_with("t:")
}

/// `text` (a `t:` address) as a value by key: the address and its key; `Err` with the
/// refusal's code and detail otherwise.
pub(crate) fn value_by_key(text: &str) -> Result<(TableAddress, String, String), (&'static str, &'static str)> {
    let parsed = ooxml_sheets::address::parse_address(text.trim_matches(ooxml_base::pystr::py_space));
    let Ok(ooxml_sheets::address::Address::Table(address)) = parsed else {
        return Err(("bad_address", "a value by key: t:stock/<key>/<column>"));
    };
    let selection = address.selection();
    match (selection.row(), selection.column()) {
        (Some(Row::Position(_) | Row::Range { .. } | Row::Keys(_) | Row::Every), _) => {
            Err(("positional", "write one value as t:<table>/<key>/<column>"))
        }
        (Some(Row::Key(key)), Some(Column::Name(column))) => {
            let (key, column) = (key.clone(), column.clone());
            Ok((address, key, column))
        }
        _ => Err(("bad_address", "one value of a table by key: t:<table>/<key>/<column>")),
    }
}

/// `address`'s row by `key`, the address an allocation names: `t:stock/Lamp`.
pub(crate) fn row_address(address: &TableAddress, key: &str) -> Option<TableAddress> {
    let selection = Selection::new(Some(Row::Key(key.to_owned())), None).ok()?;
    TableAddress::new(address.base().clone(), selection).ok()
}

impl<'h, 'a> Keys<'h, 'a> {
    pub(crate) fn new(head: &'a Head<'h>) -> Keys<'h, 'a> {
        Keys {
            head,
            regions: HashMap::new(),
            columns: HashMap::new(),
        }
    }

    /// The table `address` names, found once: its name (`t:stock`); `Err` the refusal's
    /// detail.
    fn table(&mut self, address: &TableAddress, not_found: &str) -> Result<Result<String, String>, ToolError> {
        let head = self.head;
        match head
            .regions
            .find(head.book, &address.whole(), head.sources, head.settings)
        {
            Ok(region) => {
                let name = region.whole_text();
                self.regions.entry(name.clone()).or_insert_with(|| region.into_owned());
                Ok(Ok(name))
            }
            Err(error) => Ok(Err(lookup_refusal(&error, not_found)?)),
        }
    }

    fn region(&self, table: &str) -> Option<&Region> {
        self.regions.get(table)
    }

    /// `table`'s key column, read once; `None` noted as refused (`no_key_column`,
    /// `formula_key`).
    fn key_column(
        &mut self,
        table: &str,
        refuse: &mut dyn FnMut(&'static str, String),
    ) -> Result<Option<&KeyColumn>, ToolError> {
        let Some(region) = self.regions.get(table) else {
            return Ok(None);
        };
        let Some(key) = region.key.clone() else {
            refuse("no_key_column", format!("{table}: its owner declares one (key)"));
            return Ok(None);
        };
        if !self.columns.contains_key(table) {
            let read = self.read_keys(region, &key)?;
            self.columns.insert(table.to_owned(), read);
        }
        let Some(Some(found)) = self.columns.get(table) else {
            return Ok(None);
        };
        if found.formulas > 0 {
            refuse(
                "formula_key",
                format!(
                    "{table}: its key column {} holds a formula in {} data row(s), whose keys are cached results \
                     that move with the rows; declare a key column of values the application supplies (key)",
                    repr_str(&key),
                    found.formulas
                ),
            );
            return Ok(None);
        }
        Ok(Some(found))
    }

    fn read_keys(&self, region: &Region, key: &str) -> Result<Option<KeyColumn>, ToolError> {
        let head = self.head;
        let Ok(offset) = region.column_index(key) else {
            return Ok(None);
        };
        let cells = read_region(head.book, region, (head.settings, head.sources))
            .map_err(|e| ToolError::internal(e.message, WHERE))?;
        let mut out = KeyColumn {
            first: HashMap::new(),
            duplicates: HashSet::new(),
            formulas: 0,
            numbers: true,
        };
        for position in 1..=region.rows() {
            let cell = cells.cell(position, offset);
            if cell.is_some_and(|c| c.formula.is_some()) {
                out.formulas += 1;
            }
            if !cell.is_some_and(|c| c.t == ValueType::Number) {
                out.numbers = false;
            }
            if let Some(text) = key_text(cell) {
                match out.first.entry(text) {
                    Entry::Occupied(found) => {
                        out.duplicates.insert(found.key().clone());
                    }
                    Entry::Vacant(slot) => {
                        slot.insert(position);
                    }
                }
            }
        }
        Ok(Some(out))
    }

    /// The cell `text` (a `t:` address of one value by key) names: found, or a [`NewCell`]
    /// where `allocated` holds its table and key; `None` when refused (noted in `refusals`,
    /// the item `shown` by its place in the call).
    pub(crate) fn resolve(
        &mut self,
        (text, shown): (&str, &str),
        allocated: &HashSet<TableKey>,
        refusals: &mut Refusals,
    ) -> Result<Option<Resolved<'h>>, ToolError> {
        let mut refuse = |code: &'static str, detail: Option<String>| refusals.add(code, shown, detail);
        let (address, key, column) = match value_by_key(text) {
            Ok(found) => found,
            Err((code, detail)) => {
                refuse(code, Some(detail.into()));
                return Ok(None);
            }
        };
        let table = match self.table(&address, "no such table or column")? {
            Ok(table) => table,
            Err(detail) => {
                refuse("bad_address", Some(detail));
                return Ok(None);
            }
        };
        refusals.aim(shown, &table);
        let mut refuse = |code: &'static str, detail: Option<String>| refusals.add(code, shown, detail);
        let Some(region) = self.region(&table) else {
            return Ok(None);
        };
        let Ok(index) = region.column_index(&column) else {
            refuse("bad_address", Some("no such table or column".into()));
            return Ok(None);
        };
        if let Some(source) = region.derived.get(index).cloned().flatten() {
            refuse(
                "derived_column",
                Some(format!(
                    "{table}'s column {} is read from column {} by the table's own rules: write {table}/<key>/{source}",
                    repr_str(&column),
                    repr_str(&source)
                )),
            );
            return Ok(None);
        }
        let Some(keys) = self.key_column(&table, &mut |code, detail| refuse(code, Some(detail)))? else {
            return Ok(None);
        };
        if keys.duplicates.contains(&key) {
            refuse("duplicate_key", Some(format!("in {table}")));
            return Ok(None);
        }
        let Some(&position) = keys.first.get(&key) else {
            if allocated.contains(&(table.clone(), key.clone())) {
                return Ok(Some(Resolved::New(NewCell {
                    table,
                    key,
                    column: index,
                })));
            }
            // The item's `row`, not 0.1's Python `allocate` (`keyed-way-out-row-2026-12-06`).
            refuse(
                "missing_key",
                Some(format!(
                    "in {table}; a new row: give the item row, a free row of its capacity"
                )),
            );
            return Ok(None);
        };
        let Some(region) = self.region(&table) else {
            return Ok(None);
        };
        let (Some(data), Ok(offset)) = (region.data(), u32::try_from(index)) else {
            return Ok(None);
        };
        let own = Cell {
            row: data.first.row + u32::try_from(position - 1).unwrap_or(0),
            column: region.area.first.column + offset,
        };
        Ok(self.real(region, own).map(Resolved::Found))
    }

    /// The sheet's cell of `region`'s own `cell`.
    fn real(&self, region: &Region, cell: Cell) -> Option<Found<'h>> {
        let (sheet, cell) = match &region.span {
            None => (region.sheet.as_str(), cell),
            Some(span) => {
                let (sheet, area) = span
                    .located(Area {
                        first: cell,
                        last: cell,
                    })
                    .into_iter()
                    .next()?;
                (sheet, area.first)
            }
        };
        Some(Found {
            sheet: self.sheet(sheet)?,
            cell,
        })
    }

    fn sheet(&self, name: &str) -> Option<&'h SheetEntry> {
        let book: &'h ooxml_sheets::Workbook = self.head.book;
        book.sheets().iter().find(|s| s.name == name)
    }

    /// The rows the call allocates, read (0.1's `allocations`); each refused (`refusals`,
    /// named `allocate[n]`) left out.
    pub(crate) fn allocations(
        &mut self,
        given: &[Allocate],
        refusals: &mut Refusals,
    ) -> Result<Vec<Allocation>, ToolError> {
        let mut out = Vec::new();
        for (n, item) in given.iter().enumerate() {
            let shown = format!("allocate[{n}]");
            let Some(row) = u32::try_from(item.row).ok().filter(|r| *r >= 1) else {
                refusals.add(
                    "bad_value",
                    &shown,
                    Some("a row is the sheet's row number, a whole number".into()),
                );
                continue;
            };
            let table = match self.table(&item.address, "no such table")? {
                Ok(table) => table,
                Err(detail) => {
                    refusals.add("bad_address", &shown, Some(detail));
                    continue;
                }
            };
            let Some(keys) = self.key_column(&table, &mut |code, detail| refusals.add(code, &shown, Some(detail)))?
            else {
                continue;
            };
            if keys.first.contains_key(&item.key) || keys.duplicates.contains(&item.key) {
                refusals.add(
                    "existing_key",
                    &shown,
                    Some(format!(
                        "a row of {table} has the key: write its cells by key, without allocate"
                    )),
                );
                continue;
            }
            refusals.aim(&shown, &table);
            out.push(Allocation {
                table,
                key: item.key.clone(),
                row,
                shown,
            });
        }
        Ok(out)
    }

    /// The rows the allocations give their keys, each checked (0.1's `allocate`, its
    /// `explicit` alone): the rows by table and key, and the code and detail of each that
    /// gets none.
    pub(crate) fn assign(
        &self,
        writer: &mut WorkbookWriter,
        explicit: &[Allocation],
    ) -> Result<Assigned<'h>, ToolError> {
        let mut rows = HashMap::new();
        let mut refused: Refused = HashMap::new();
        let mut named: HashMap<TableKey, usize> = HashMap::new();
        let mut tables: Vec<&str> = Vec::new();
        for item in explicit {
            *named.entry(item.table_key()).or_default() += 1;
            if !tables.contains(&item.table.as_str()) {
                tables.push(&item.table);
            }
        }
        for name in tables {
            let items: Vec<&Allocation> = explicit.iter().filter(|a| a.table == name).collect();
            let Some(region) = self.region(name) else { continue };
            let Some(room) = region.capacity_rows() else {
                for item in &items {
                    refused.insert(
                        item.table_key(),
                        ("no_capacity", format!("{name}: its owner declares one (capacity)")),
                    );
                }
                continue;
            };
            let Some(sheet) = self.sheet(&room.sheet) else { continue };
            let mut rows_named: HashMap<u32, usize> = HashMap::new();
            for item in &items {
                *rows_named.entry(item.row).or_default() += 1;
            }
            let mut good = Vec::new();
            for item in &items {
                let twice = named.get(&item.table_key()).copied().unwrap_or(0) > 1
                    || rows_named.get(&item.row).copied().unwrap_or(0) > 1;
                let why = unfit(writer, (name, region), (&room, sheet), item.row, twice)?;
                match why {
                    Some(why) => {
                        refused.insert(item.table_key(), why);
                    }
                    None => good.push(*item),
                }
            }
            let expected = room.last + 1..room.last + 1 + u32::try_from(good.len()).unwrap_or(0);
            for item in good {
                if !expected.contains(&item.row) {
                    refused.insert(
                        item.table_key(),
                        (
                            "capacity_gap",
                            format!(
                                "rows are taken in order, with no blank row between: the next free row of {name} is {}",
                                room.last + 1
                            ),
                        ),
                    );
                    continue;
                }
                let key_index = region
                    .key
                    .as_deref()
                    .and_then(|k| region.column_index(k).ok())
                    .unwrap_or(0);
                let numbers = self
                    .columns
                    .get(name)
                    .and_then(Option::as_ref)
                    .is_some_and(|k| k.numbers);
                rows.insert(
                    item.table_key(),
                    NewRow {
                        sheet,
                        row: item.row,
                        key_column: room.columns.get(key_index).copied().unwrap_or(room.left),
                        number: key_number(&item.key, numbers && region.rows() > 0),
                        columns: room.columns.clone(),
                    },
                );
            }
        }
        Ok((rows, refused))
    }
}

/// Why `row`, allocated in `name`'s capacity `room` (on `sheet`), is refused (0.1's
/// `allocate`, in its order); `twice`: its key or row allocated twice.
fn unfit(
    writer: &mut WorkbookWriter,
    (name, region): (&str, &Region),
    (room, sheet): (&Capacity, &SheetEntry),
    row: u32,
    twice: bool,
) -> Result<Option<(&'static str, String)>, ToolError> {
    Ok(Some(if twice {
        ("allocated_twice", "a key and a row are allocated once".to_owned())
    } else if room.free() == 0 {
        (
            "capacity_full",
            format!("{name} holds {} rows at most", region.capacity.unwrap_or(0)),
        )
    } else if !(room.first..=room.end).contains(&row) {
        (
            "not_capacity",
            format!(
                "{name}'s capacity is rows {} to {}, {} free from row {}",
                room.first,
                room.end,
                room.free(),
                room.last + 1
            ),
        )
    } else if row <= room.last {
        (
            "data_row",
            format!(
                "row {row} is one of {name}'s data rows; its free rows start at row {}",
                room.last + 1
            ),
        )
    } else if !row_empty(writer, sheet.stored_name(), row, (room.left, room.right))? {
        (
            "not_free",
            format!("row {row} holds a value or a formula in {name}'s columns"),
        )
    } else {
        return Ok(None);
    }))
}

/// Whether `row` of the sheet stored as `name` holds nothing from column `left` to `right`
/// (0.1's `row_empty`: no value and no formula; a cell with only a format is empty).
fn row_empty(writer: &mut WorkbookWriter, name: &str, row: u32, (left, right): (u32, u32)) -> Result<bool, ToolError> {
    for column in left..=right {
        if !writer
            .is_empty(name, Cell { row, column })
            .map_err(|e| ToolError::internal(e.to_string(), WHERE))?
        {
            return Ok(false);
        }
    }
    Ok(true)
}

/// A new key cell's number (0.1's `_key_value`): the key's whole number where it is one's
/// digits (`-?(0|[1-9][0-9]{0,14})`) and `numbers` (every key cell of the table holds one).
fn key_number(key: &str, numbers: bool) -> Option<f64> {
    if !numbers {
        return None;
    }
    let digits = key.strip_prefix('-').unwrap_or(key);
    let whole = !digits.is_empty()
        && digits.len() <= 15
        && digits.bytes().all(|b| b.is_ascii_digit())
        && (digits == "0" || !digits.starts_with('0'));
    #[allow(clippy::cast_precision_loss)]
    whole.then(|| key.parse::<i64>().ok().map(|n| n as f64)).flatten()
}

#[cfg(test)]
mod tests {
    use super::{key_number, value_by_key};

    #[test]
    fn a_value_by_key_is_one_value_by_key_never_by_place() {
        assert!(value_by_key(" t:stock/Kettle/Qty ").is_ok());
        assert_eq!(value_by_key("t:stock/#3/Qty").err().map(|e| e.0), Some("positional"));
        assert_eq!(value_by_key("t:stock/*/Qty").err().map(|e| e.0), Some("positional"));
        assert_eq!(value_by_key("t:stock/Kettle").err().map(|e| e.0), Some("bad_address"));
        assert_eq!(value_by_key("t:stock/Kettle/*").err().map(|e| e.0), Some("bad_address"));
    }

    #[test]
    fn a_new_key_is_a_number_only_where_every_key_is_one() {
        assert_eq!(key_number("42", true), Some(42.0));
        assert_eq!(key_number("-7", true), Some(-7.0));
        assert_eq!(key_number("042", true), None);
        assert_eq!(key_number("42", false), None);
        assert_eq!(key_number("1234567890123456", true), None);
    }
}

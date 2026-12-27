//! Owns: what an address names as cells for `xlsx_read` ([`Found`], 0.1's `_Found` and
//! `_cells`): a sheet's cell or range, clipped to the used range, or a table's selection --
//! its canonical text, the label a summary gives it, the sheet as a result names it, the
//! area to read and the rows of a key set, the columns picked -- and those cells read, a
//! page at a time, with the array blocks over them.
//!
//! Must not: page or shape a result.

use super::calculate::Calculating;
use super::page::{ReadValue, Shown};
use super::withheld::judged;
use super::{describe, read_error};
use crate::args::XlsxRead;
use crate::call::BookCall;
use crate::markdown::cell_markdown;
use ooxml_base::pyfmt::repr_str;
use ooxml_sheets::address::{
    format_range, quote_sheet, Address, Column, RangeAddress, Row, Selection, Span, TableAddress,
};
use ooxml_sheets::book::SheetEntry;
use ooxml_sheets::cells::{read_area, read_area_rows, SharedGroups, TypedCell, ValueType};
use ooxml_sheets::source::{read_table, NamesRows, NearKey, Region, Served, SourceError, SourceErrorKind, TableCells};
use ooxml_sheets::{Area, Cell};
use ooxml_tools::{Refusal, ToolError, TryCall, WayOut};
use serde_json::{Map, Value};
use std::borrow::Cow;
use std::cell::RefCell;

/// A page's cells as read, and the shared formula groups the pass over them passed.
type Window<'g> = (Vec<Vec<ReadValue>>, Cow<'g, SharedGroups>);

/// Where the cells are read from.
enum Source<'c> {
    /// A sheet's cells, the sheet as an address writes it.
    Sheet(&'c SheetEntry, String),
    /// A table's selection.
    Table(Box<TableCells<'c>>),
}

/// What an address names, as cells.
pub(super) struct Found<'c> {
    /// The address, canonical.
    pub(super) text: String,
    /// The same without a key (a summary never gives cell content).
    pub(super) label: String,
    /// What a cursor belongs to: the address, and the columns asked for.
    pub(super) token: String,
    /// The sheet as a result names it (both its forms); `None` for a table over sheets.
    pub(super) sheet: Option<Value>,
    /// The cells to read (`None`: none, or a key set's rows).
    pub(super) area: Option<Area>,
    /// The range asked for, when it was clipped.
    pub(super) requested: Option<String>,
    /// A table's column names.
    pub(super) columns: Option<Vec<String>>,
    /// A key set's rows by position, in its order.
    pub(super) rows: Option<Vec<usize>>,
    /// The columns asked for, each one's place in its table (from 0), in their order.
    pub(super) pick: Option<Vec<usize>>,
    /// What the read says of how it took its arguments (`key` read as something else).
    pub(super) notes: Vec<String>,
    /// The range asked for, before it was clipped to the used range (`None`: `area`).
    pub(super) whole: Option<Area>,
    /// Whether formulas given are judged for reaching a cell hidden from the model.
    judging: bool,
    /// How its formula cells are calculated; `None`: they are given as saved.
    calculating: Option<RefCell<Calculating<'c>>>,
    source: Source<'c>,
}

impl<'c> Found<'c> {
    /// What `address` names in the workbook of `call`, as `args` read it.
    pub(super) fn of(call: &BookCall<'c>, address: &Address, args: &XlsxRead) -> Result<Found<'c>, ToolError> {
        let mut found = Found::named(call, address, args)?;
        found.judging = args.formulas == Some(true) && call.regions.withholds();
        Ok(found)
    }

    /// These cells, their formulas calculated where they have no saved value Excel would keep.
    pub(super) fn calculating(mut self, by: Calculating<'c>) -> Found<'c> {
        self.calculating = Some(RefCell::new(by));
        self
    }

    /// What `address` names, as cells.
    fn named(call: &BookCall<'c>, address: &Address, args: &XlsxRead) -> Result<Found<'c>, ToolError> {
        match address {
            Address::Ref(reference) => Err(ToolError::refusal(
                Refusal::NotFound,
                format!("no call has defined {reference}"),
                describe(call),
            )
            .at("target")),
            Address::Table(table) => Found::table(call, table, args),
            Address::Range(range) => {
                for (name, given) in [("key", args.key.is_some()), ("columns", args.columns.is_some())] {
                    if given {
                        let message = if name == "key" {
                            "key is for a t: target: the column holding the key of a row by key (t:Parts/BX-17)"
                        } else {
                            "columns is for a t: target: its columns to read; a range of cells names its own"
                        };
                        return Err(without(call, name, message));
                    }
                }
                Found::range(call, range)
            }
            Address::Dataset(_) => {
                // xlsx_read reads a dataset before it addresses the workbook (read::dataset)
                debug_assert!(false, "a dataset reached xlsx_read's workbook addressing");
                Err(ToolError::internal(
                    "xlsx_read of a dataset reached the workbook's addressing; a d: target is read as a table",
                    "xlsx_read",
                ))
            }
        }
    }

    /// A sheet's cell or range: a rectangle of more than one cell, whole columns or rows and
    /// a whole sheet clipped to the used range.
    fn range(call: &BookCall<'c>, address: &RangeAddress) -> Result<Found<'c>, ToolError> {
        let sheet = call
            .regions
            .cell_sheet(call.book, address.sheet())
            .map_err(|e| at_target(&e, read_error(call, e.clone())))?;
        let mut area = Some(address.area());
        let mut requested = None;
        if address.kind() != ooxml_sheets::address::Kind::Cell {
            let used = call
                .sources
                .facts(call.book, sheet, call.settings)
                .map_err(|e| read_error(call, e))?
                .used;
            area = if address.span() == Span::Cells {
                used.and_then(|u| intersect(address.area(), u))
            } else {
                address.clipped(used)
            };
            if area != Some(address.area()) {
                requested = Some(address.to_string());
            }
        }
        let text = address.to_string();
        Ok(Found {
            label: text.clone(),
            token: text.clone(),
            text,
            sheet: Some(forms(sheet)),
            area,
            requested,
            columns: None,
            rows: None,
            pick: None,
            notes: Vec::new(),
            whole: Some(address.area()),
            judging: false,
            calculating: None,
            source: Source::Sheet(sheet, sheet.written()),
        })
    }

    /// A table's, name's or region's selection, `columns` picked.
    fn table(call: &BookCall<'c>, address: &TableAddress, args: &XlsxRead) -> Result<Found<'c>, ToolError> {
        let mut notes = Vec::new();
        let (address, key, columns) = match &args.key {
            Some(key) => keyed(call, address, key, args.columns.clone(), &mut notes)?,
            None => (address.clone(), None, args.columns.clone()),
        };
        let (address, wanted) = unpicked(&address, columns.as_deref())?;
        let by_key = matches!(address.selection().row(), Some(Row::Key(_) | Row::Keys(_)));
        let cells = read_table(call.tables(), &address, key.as_deref()).map_err(|e| {
            if by_key && missed(&e) {
                elsewhere(call, &address, e)
            } else {
                read_error(call, e)
            }
        })?;
        let region: &Region = &cells.region;
        let pick = match wanted {
            Some(names) => Some(picked(call, region, &names)?),
            None => None,
        };
        let selected = &cells.selected;
        let columns: Vec<String> = match (&pick, &selected.column) {
            (Some(pick), _) => pick.iter().filter_map(|p| region.columns.get(*p).cloned()).collect(),
            (None, Some(column)) => vec![column.clone()],
            (None, None) => region.columns.clone(),
        };
        let whole = region.whole_text();
        notes.extend(near_note(region, &selected.near));
        let mut label = selected.address.clone();
        let mut rows = None;
        match address.selection().row() {
            Some(Row::Key(_)) => label = format!("a {} by key of {whole}", selected.kind),
            Some(Row::Keys(keys)) => {
                label = format!("{} {} by key of {whole}", keys.len(), selected.kind);
                rows = Some(selected.positions.clone());
            }
            _ => {}
        }
        let area = match rows {
            Some(_) => None,
            None => selected_area(call, region, &selected.positions, selected.column.as_deref())?,
        };
        let sheet = match &region.span {
            Some(_) => None,
            None => call.book.sheets().iter().find(|s| s.name == region.sheet).map(forms),
        };
        let token = match &pick {
            Some(pick) => format!(
                "{}|{}",
                selected.address,
                pick.iter().map(ToString::to_string).collect::<Vec<_>>().join(",")
            ),
            None => selected.address.clone(),
        };
        Ok(Found {
            text: selected.address.clone(),
            label,
            token,
            sheet,
            area,
            requested: None,
            columns: Some(columns),
            rows,
            pick,
            notes,
            whole: None,
            judging: false,
            calculating: None,
            source: Source::Table(Box::new(cells)),
        })
    }

    /// The sheet whose cells are read, and its name as an address writes it; `None` for a
    /// table's selection.
    pub(super) fn sheet_read(&self) -> Option<(&'c SheetEntry, &str)> {
        match &self.source {
            Source::Sheet(sheet, written) => Some((*sheet, written.as_str())),
            Source::Table(_) => None,
        }
    }

    /// Whether the address is a sheet's cells (whose result says `held_by`).
    pub(super) fn on_sheet(&self) -> bool {
        matches!(self.source, Source::Sheet(..))
    }

    /// A sheet's range read clipped to its used range: the sheet, as an address writes it,
    /// the range asked for and the area read (`None`: no values); `None` for any other read.
    pub(super) fn past_values(&self) -> Option<(&'c SheetEntry, &str, Area, Option<Area>)> {
        match &self.source {
            Source::Sheet(sheet, written) => {
                let whole = self.whole?;
                (self.area != Some(whole)).then_some((*sheet, written.as_str(), whole, self.area))
            }
            Source::Table(_) => None,
        }
    }

    /// The target's rows, and the cells of a row.
    pub(super) fn extent(&self) -> (usize, usize) {
        let span = |a: u32, b: u32| usize::try_from(b - a + 1).unwrap_or(0);
        let (mut total, mut width) = self.area.map_or((0, 0), |a| {
            (span(a.first.row, a.last.row), span(a.first.column, a.last.column))
        });
        if let Some(rows) = &self.rows {
            total = rows.len();
            width = match (&self.source, rows.first()) {
                (Source::Table(cells), Some(_)) => match &cells.selected.column {
                    Some(_) => 1,
                    None => cells.region.columns.len(),
                },
                _ => width,
            };
        }
        if let Some(pick) = &self.pick {
            width = pick.len();
        }
        (total, width)
    }

    /// `area` as the sheets' range(s), as text.
    pub(super) fn located(&self, area: Area) -> String {
        match &self.source {
            Source::Sheet(_, written) => format_range(written, Some(area), Span::Cells),
            Source::Table(cells) => cells.region.located(area),
        }
    }

    /// A key set's row at `position` as its area in the table.
    pub(super) fn row_area(&self, position: usize) -> Option<Area> {
        let Source::Table(cells) = &self.source else {
            return None;
        };
        let data = cells.region.data()?;
        let row = data.first.row + as_u32(position) - 1;
        let (left, right) = match &cells.selected.column {
            Some(name) => {
                let column = data.first.column + as_u32(cells.region.column_index(name).ok()?);
                (column, column)
            }
            None => (data.first.column, data.last.column),
        };
        Some(Area {
            first: Cell { row, column: left },
            last: Cell { row, column: right },
        })
    }

    /// The cells of `page` (in the table's own rows and columns for a table), row by row, as
    /// 0.1's pass over `page` alone gave them (see [`ReadValue::confined`]): each row handed
    /// to `take` as soon as it is read, until `take` returns false. A sheet's rows after that
    /// are not read.
    ///
    /// # Errors
    /// The sheet's that cannot be read, and a cell's Markdown that cannot be given.
    pub(super) fn read_area_rows(
        &self,
        call: &BookCall<'_>,
        page: Area,
        shown: Shown,
        take: &mut dyn FnMut(Vec<ReadValue>) -> bool,
    ) -> Result<(), ToolError> {
        let Source::Sheet(sheet, _) = &self.source else {
            for row in self.read_area_in(call, page, page, shown)? {
                if !take(row) {
                    break;
                }
            }
            return Ok(());
        };
        let window: Vec<(String, Area)> = self.places(&[page]).into_iter().map(|(_, w, a)| (w, a)).collect();
        let mut failed = None;
        read_area_rows(call.book, sheet, page, call.settings, &mut |mut cells, groups| {
            let row = self.sheet_row(call, &mut cells, shown).map(|row| {
                let confined = row.into_iter().map(|value| value.confined(&window));
                confined.collect::<Vec<_>>()
            });
            match row {
                Ok(mut row) => {
                    if self.judging {
                        judged(call, std::slice::from_mut(&mut row), groups);
                    }
                    take(row)
                }
                Err(error) => {
                    failed = Some(error);
                    false
                }
            }
        })
        .map_err(|e| read_error(call, SourceError::from(e)))?;
        failed.map_or(Ok(()), Err)
    }

    /// [`Self::read_area`] in a pass over `window` (that holds `page`).
    fn read_area_in(
        &self,
        call: &BookCall<'_>,
        page: Area,
        window: Area,
        shown: Shown,
    ) -> Result<Vec<Vec<ReadValue>>, ToolError> {
        let window: Vec<(String, Area)> = self.places(&[window]).into_iter().map(|(_, w, a)| (w, a)).collect();
        let (rows, groups) = self.read_window(call, page, shown)?;
        let mut rows: Vec<Vec<ReadValue>> = rows
            .into_iter()
            .map(|row| row.into_iter().map(|value| value.confined(&window)).collect())
            .collect();
        if self.judging {
            judged(call, &mut rows, groups.as_ref());
        }
        Ok(rows)
    }

    /// A sheet's `cells`, one row of them, as a read gives them.
    fn sheet_row(
        &self,
        call: &BookCall<'_>,
        cells: &mut [TypedCell],
        shown: Shown,
    ) -> Result<Vec<ReadValue>, ToolError> {
        let why = match &self.calculating {
            Some(calculating) => calculating.borrow_mut().serve(call, cells.iter_mut())?,
            None => Vec::new(),
        };
        let mut row = cells
            .iter()
            .map(|cell| {
                let place = (own_sheet(&cell.address), cell.cell);
                let markdown = markdown_of(call, cell, shown)?;
                Ok(ReadValue::of(cell, place, shown.formats, None, call.settings, markdown))
            })
            .collect::<Result<Vec<_>, ToolError>>()?;
        for (place, why) in why {
            if let Some(value) = row.get_mut(place) {
                value.why = Some(why);
            }
        }
        Ok(row)
    }

    /// The cells of `page` as the workbook holds them, and the shared formula groups the pass
    /// over them passed.
    fn read_window(&self, call: &BookCall<'_>, page: Area, shown: Shown) -> Result<Window<'_>, ToolError> {
        match &self.source {
            Source::Sheet(sheet, _) => {
                let mut read = read_area(call.book, sheet, page, call.settings)
                    .map_err(|e| read_error(call, SourceError::from(e)))?;
                let groups = std::mem::take(&mut read.groups);
                let rows = read
                    .filled()
                    .into_iter()
                    .map(|mut row| self.sheet_row(call, &mut row, shown))
                    .collect::<Result<_, _>>()?;
                Ok((rows, Cow::Owned(groups)))
            }
            Source::Table(cells) => {
                let groups = cells
                    .groups()
                    .map_or_else(|| Cow::Owned(SharedGroups::new()), Cow::Borrowed);
                let Some(data) = cells.region.data() else {
                    return Ok((Vec::new(), groups));
                };
                let rows = (page.first.row..=page.last.row)
                    .map(|row| {
                        let position = as_usize(row - data.first.row) + 1;
                        let offset = |column: u32| as_usize(column - data.first.column);
                        let columns = page.first.column..=page.last.column;
                        let served = match &self.calculating {
                            Some(calculating) => {
                                let offsets = columns.clone().map(offset);
                                calculating.borrow_mut().table_row(call, cells, position, offsets)?
                            }
                            None => Served::default(),
                        };
                        columns
                            .map(|column| served_value(cells, (position, offset(column)), &served, shown, call))
                            .collect::<Result<Vec<_>, ToolError>>()
                    })
                    .collect::<Result<_, _>>()?;
                Ok((rows, groups))
            }
        }
    }

    /// The rows of a key set at `positions`, each its whole row (or its column).
    pub(super) fn read_positions(
        &self,
        call: &BookCall<'_>,
        positions: &[usize],
        shown: Shown,
    ) -> Result<Vec<Vec<ReadValue>>, ToolError> {
        // 0.1 read a key set's rows in one pass, from the first to the last.
        let (first, last) = (positions.iter().min(), positions.iter().max());
        let window = first
            .and_then(|f| self.row_area(*f))
            .zip(last.and_then(|l| self.row_area(*l)));
        let mut out = Vec::with_capacity(positions.len());
        for position in positions {
            match (self.row_area(*position), window) {
                (Some(area), Some((top, bottom))) => {
                    let window = Area {
                        first: top.first,
                        last: bottom.last,
                    };
                    out.extend(self.read_area_in(call, area, window, shown)?);
                }
                _ => out.push(Vec::new()),
            }
        }
        Ok(out)
    }

    /// `areas` (the table's own) as each sheet's name, its written form and its cells.
    pub(super) fn places(&self, areas: &[Area]) -> Vec<(String, String, Area)> {
        match &self.source {
            Source::Sheet(sheet, written) => areas
                .iter()
                .map(|a| (sheet.name.clone(), written.clone(), *a))
                .collect(),
            Source::Table(cells) => match &cells.region.span {
                None => areas
                    .iter()
                    .map(|a| (cells.region.sheet.clone(), written(&cells.region.sheet), *a))
                    .collect(),
                Some(span) => areas
                    .iter()
                    .flat_map(|a| span.located(*a))
                    .map(|(sheet, area)| (sheet.to_owned(), written(sheet), area))
                    .collect(),
            },
        }
    }

    /// The merged areas (with `merges`) and array blocks that overlap any of `areas` (the
    /// table's own), as `{"merges": [...], "arrays": [...]}`, each when there are any (0.1's
    /// `_extras`).
    pub(super) fn extras(
        &self,
        call: &BookCall<'_>,
        areas: &[Area],
        merges: bool,
    ) -> Result<Map<String, Value>, ToolError> {
        let mut sheets: Vec<(String, String, Vec<Area>)> = Vec::new();
        for (name, written, area) in self.places(areas) {
            match sheets.iter_mut().find(|(_, w, _)| *w == written) {
                Some((_, _, list)) => list.push(area),
                None => sheets.push((name, written, vec![area])),
            }
        }
        let mut blocks: Vec<String> = Vec::new();
        let mut merged: Vec<String> = Vec::new();
        for (name, written, list) in sheets {
            let Some(entry) = call.book.sheets().iter().find(|s| s.name == name) else {
                continue;
            };
            if !entry.holds_cells() {
                continue;
            }
            let facts = call
                .sources
                .facts(call.book, entry, call.settings)
                .map_err(|e| read_error(call, e))?;
            if merges {
                for merge in &facts.merges {
                    if list.iter().any(|a| overlaps(*merge, *a)) {
                        let text = format_range(&written, Some(*merge), Span::Cells);
                        if !merged.contains(&text) {
                            merged.push(text);
                        }
                    }
                }
            }
            for block in &facts.arrays {
                if list.iter().any(|a| overlaps(*block, *a)) {
                    let text = format_range(&written, Some(*block), Span::Cells);
                    if !blocks.contains(&text) {
                        blocks.push(text);
                    }
                }
            }
        }
        let mut out = Map::new();
        if !merged.is_empty() {
            out.insert("merges".into(), merged.into_iter().map(Value::from).collect());
        }
        if !blocks.is_empty() {
            out.insert("arrays".into(), blocks.into_iter().map(Value::from).collect());
        }
        Ok(out)
    }

    /// The cells withheld from the model on the sheets read, by the sheet as an address
    /// writes it.
    pub(super) fn withheld(&self, call: &BookCall<'_>) -> Vec<(String, Vec<Area>)> {
        self.sheets()
            .into_iter()
            .filter(|(name, _)| !name.is_empty())
            .filter_map(|(name, written)| {
                let hidden = call.regions.withheld(&name);
                (!hidden.is_empty()).then_some((written, hidden))
            })
            .collect()
    }

    /// The sheets read (0.1's `_Found.sheets`), each its name and as an address writes it.
    pub(super) fn sheets(&self) -> Vec<(String, String)> {
        let names: Vec<String> = match &self.source {
            Source::Sheet(sheet, _) => vec![sheet.name.clone()],
            Source::Table(cells) => match &cells.region.span {
                None => vec![cells.region.sheet.clone()],
                Some(span) => span.parts.iter().map(|p| p.sheet.clone()).collect(),
            },
        };
        names
            .into_iter()
            .map(|name| {
                let shown = written(&name);
                (name, shown)
            })
            .collect()
    }
}

/// The table's value at `position` and `offset`, cleaned where a rule changed it; blank at
/// its place where the sheet stores no cell.
pub(super) fn table_value(
    cells: &TableCells<'_>,
    position: usize,
    offset: usize,
    shown: Shown,
    call: &BookCall<'_>,
) -> Result<ReadValue, ToolError> {
    let place = cells
        .place(position, offset)
        .unwrap_or_else(|| (String::new(), Cell { row: 1, column: 1 }));
    Ok(match cells.cell(position, offset) {
        Some(cell) => ReadValue::of(
            &cell,
            (place.0, cell.cell),
            shown.formats,
            cells.cleaned(position, offset),
            call.settings,
            markdown_of(call, &cell, shown)?,
        ),
        None => ReadValue::blank(place),
    })
}

/// [`table_value`] with its calculated value, where `served` has one, a column's rules applied
/// to it.
pub(super) fn served_value(
    cells: &TableCells<'_>,
    (position, offset): (usize, usize),
    served: &Served,
    shown: Shown,
    call: &BookCall<'_>,
) -> Result<ReadValue, ToolError> {
    let own = served.why.iter().find(|((_, o), _)| *o == offset);
    let why = |value: &ReadValue, filled: bool| {
        let own = own.filter(|_| filled || value.json.contains_key("formula"));
        own.map(|(_, why)| why.clone())
    };
    let Some((_, cell)) = served.cells.iter().find(|((_, o), _)| *o == offset) else {
        let mut value = table_value(cells, position, offset, shown, call)?;
        value.why = why(&value, false);
        return Ok(value);
    };
    let sheet = cells
        .place(position, offset)
        .map_or_else(String::new, |(sheet, _)| sheet);
    let cleaned = cells.clean_as(offset, cell);
    let markdown = markdown_of(call, cell, shown)?;
    let cleaned = cleaned.as_ref().map(|c| c.given());
    let place = (sheet, cell.cell);
    let mut value = ReadValue::of(cell, place, shown.formats, cleaned, call.settings, markdown);
    value.why = why(&value, cell.filled.is_some());
    Ok(value)
}

/// The value at `position` and `offset` of a pass over some of a table's columns (0.1's
/// `Workbook._read` of their data rows alone): cleaned where a rule changed it, a shared
/// formula knowing its group only when the group's first cell lies in `window`
/// ([`pass_window`]); blank at its place where the sheet stores no cell.
pub(super) fn pass_value(
    call: &BookCall<'_>,
    cells: &TableCells<'_>,
    (position, offset): (usize, usize),
    window: &[(String, Area)],
) -> ReadValue {
    match cells.cell(position, offset) {
        Some(cell) => {
            let place = cells
                .place(position, offset)
                .map_or_else(|| (String::new(), cell.cell), |(sheet, _)| (sheet, cell.cell));
            ReadValue::of(
                &cell,
                place,
                false,
                cells.cleaned(position, offset),
                call.settings,
                None,
            )
            .confined(window)
        }
        None => ReadValue::blank(
            cells
                .place(position, offset)
                .unwrap_or_else(|| (String::new(), Cell { row: 1, column: 1 })),
        ),
    }
}

/// A pass's window: the data rows (`data`) of the columns from `left` to `right` (the
/// region's own), as each sheet's written name and its cells.
pub(super) fn pass_window(cells: &TableCells<'_>, data: Area, (left, right): (usize, usize)) -> Vec<(String, Area)> {
    let at = |offset: usize| data.first.column + u32::try_from(offset).unwrap_or(0);
    let own = Area {
        first: Cell {
            row: data.first.row,
            column: at(left),
        },
        last: Cell {
            row: data.last.row,
            column: at(right),
        },
    };
    let written = |sheet: &str| quote_sheet(sheet).unwrap_or_else(|_| sheet.to_owned());
    match &cells.region.span {
        None => vec![(written(&cells.region.sheet), own)],
        Some(span) => span
            .located(own)
            .into_iter()
            .map(|(sheet, area)| (written(sheet), area))
            .collect(),
    }
}

/// A text cell's Markdown (0.1's `Value.markdown`), when `shown` asks for it.
fn markdown_of(call: &BookCall<'_>, cell: &TypedCell, shown: Shown) -> Result<Option<String>, ToolError> {
    if !shown.markdown || cell.t != ValueType::Text {
        return Ok(None);
    }
    let runs = call
        .book
        .text_runs(cell)
        .map_err(|e| read_error(call, SourceError::from(e)))?;
    Ok(Some(cell_markdown(&runs)))
}

/// `address` without its column where `columns` are asked for (the column then first among
/// the columns to read): the address read, and the columns to pick.
fn unpicked(
    address: &TableAddress,
    columns: Option<&[String]>,
) -> Result<(TableAddress, Option<Vec<String>>), ToolError> {
    let selection = address.selection();
    Ok(match columns {
        Some(columns) => {
            let mut wanted: Vec<String> = match selection.column() {
                Some(Column::Name(name)) => vec![name.clone()],
                _ => Vec::new(),
            };
            wanted.extend(columns.iter().cloned());
            let row = selection.row().cloned();
            let bare = Selection::new(row, None)
                .and_then(|s| TableAddress::new(address.base().clone(), s))
                .map_err(|e| ToolError::internal(e.0, "tools-sheets read"))?;
            (bare, Some(wanted))
        }
        None => (address.clone(), None),
    })
}

/// The places (from 0) of the columns `names` in `region`, each once, in their order.
fn picked(call: &BookCall<'_>, region: &Region, names: &[String]) -> Result<Vec<usize>, ToolError> {
    let mut pick: Vec<usize> = Vec::new();
    for name in names {
        let index = region.column_index(name).map_err(|e| read_error(call, e))?;
        if !pick.contains(&index) {
            pick.push(index);
        }
    }
    Ok(pick)
}

/// The rows at `positions` (from the first to the last) of `region`, in its own rows and
/// columns: every column, or the one `column` names; `None` when there are none.
pub(super) fn selected_area(
    call: &BookCall<'_>,
    region: &Region,
    positions: &[usize],
    column: Option<&str>,
) -> Result<Option<Area>, ToolError> {
    let (Some(data), Some(first), Some(last)) = (region.data(), positions.first(), positions.last()) else {
        return Ok(None);
    };
    let (left, right) = match column {
        Some(name) => {
            let at = region.column_index(name).map_err(|e| read_error(call, e))?;
            let column = data.first.column + as_u32(at);
            (column, column)
        }
        None => (data.first.column, data.last.column),
    };
    Ok(Some(Area {
        first: Cell {
            row: data.first.row + as_u32(*first) - 1,
            column: left,
        },
        last: Cell {
            row: data.first.row + as_u32(*last) - 1,
            column: right,
        },
    }))
}

/// Whether a row by key was refused because its key column does not find it: no one key
/// column, or no row with that key in it.
fn missed(error: &SourceError) -> bool {
    matches!(
        error.kind,
        SourceErrorKind::Region("no_key_column") | SourceErrorKind::NotFound { what: "key" }
    )
}

/// A key `address` names that its table's key column does not find, as 0.1's `_elsewhere`
/// gave it: the columns that can be the key and hold it, where there are any, as the options
/// for `key`; else the library's own refusal.
fn elsewhere(call: &BookCall<'_>, address: &TableAddress, error: SourceError) -> ToolError {
    let Ok(table) = whole_table(call, address) else {
        return read_error(call, error);
    };
    let holding = match holders(call, &table, address) {
        Ok(holding) => holding,
        Err(stopped) => return stopped,
    };
    if holding.is_empty() {
        return read_error(call, error);
    }
    let names: Vec<String> = holding.iter().map(|c| repr_str(c)).collect();
    let held = format!(
        "{} {}",
        names.join(", "),
        if holding.len() == 1 { "holds" } else { "hold" }
    );
    let options = WayOut::names(holding.iter().cloned()).unwrap_or_else(|| describe(call));
    match error.kind {
        SourceErrorKind::Region(code) => ToolError::refusal(
            Refusal::Refused,
            format!(
                "{} has no one key column ({} can be); {held} target's key: give key",
                table.region.whole_text(),
                error.valid_options.len()
            ),
            options,
        )
        .at("key")
        .with_detail("code", Value::from(code)),
        _ => ToolError::refusal(
            Refusal::NotFound,
            format!("{}; {held} it: give key", error.message),
            options,
        )
        .at("key")
        .with_detail("what", Value::from("key")),
    }
}

/// The table `address` names, whole: every data row read (its key columns found over them).
fn whole_table<'c>(call: &BookCall<'c>, address: &TableAddress) -> Result<TableCells<'c>, SourceError> {
    read_table(call.tables(), &address.whole(), None)
}

/// The columns that can be `address`'s key and hold every key it names (0.1's `_holders`):
/// the table's key column alone when it has one, else each column that can be its key.
///
/// # Errors
/// The call was cancelled, or the workbook cannot be read.
fn holders(call: &BookCall<'_>, table: &TableCells<'_>, address: &TableAddress) -> Result<Vec<String>, ToolError> {
    let columns = table.key_columns().map_err(|e| read_error(call, e))?;
    let held = columns.into_iter().filter(|column| finds(call, address, column));
    Ok(held.collect())
}

/// `key` as the column holding the key of `address`'s row (or rows) by key; or, where it
/// cannot be that, what it was meant as, with a note (never the key: cell content) -- a
/// column to read (`t:Parts/BX-17` with `key: "Bin"`, or any target with no row by key), or
/// the row's key itself (`t:Parts` with `key: "BX-17"`), as 0.1's `_keyed` took it. The
/// address, the key column and the columns to read.
fn keyed(
    call: &BookCall<'_>,
    address: &TableAddress,
    key: &str,
    columns: Option<Vec<String>>,
    notes: &mut Vec<String>,
) -> Result<Keyed, ToolError> {
    let table = whole_table(call, address).map_err(|e| read_error(call, e))?;
    let whole = table.region.whole_text();
    let named = table
        .region
        .column_index(key)
        .ok()
        .and_then(|i| table.region.columns.get(i).cloned());
    let selection = address.selection();
    let row = selection.row();
    let by_key = matches!(row, Some(Row::Key(_) | Row::Keys(_)));
    let Some(named) = named else {
        let as_row = Selection::new(Some(Row::Key(key.to_owned())), selection.column().cloned())
            .and_then(|s| TableAddress::new(address.base().clone(), s));
        if row.is_none() {
            if let Ok(as_row) = as_row {
                if let [only] = holders(call, &table, &as_row)?.as_slice() {
                    notes.push(format!(
                        "key read as the key of the row to read: key is the column holding it, and the row goes in target ({whole}/<key>)"
                    ));
                    return Ok((as_row, Some(only.clone()), columns));
                }
            }
        }
        let mut options = table.key_candidates().map_err(|e| read_error(call, e))?;
        if options.is_empty() {
            options.clone_from(&table.region.columns);
        }
        options.truncate(50);
        let way_out = WayOut::names(options).unwrap_or_else(|| describe(call));
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            format!(
                "key is the column of {whole} holding the key in target, one of valid_options; the row goes in target ({whole}/<key>), the columns to read in columns"
            ),
            way_out,
        )
        .at("key"));
    };
    if !by_key {
        notes.push(format!(
            "key read as a column to read: key is the column holding the key of a row by key ({whole}/<key>); columns picks columns"
        ));
        return Ok((address.clone(), None, also(address, columns, named)));
    }
    if finds(call, address, &named) {
        return Ok((address.clone(), Some(named), columns));
    }
    let holding = holders(call, &table, address)?;
    let [only] = holding.as_slice() else {
        // used as given: the lookup says what is wrong
        return Ok((address.clone(), Some(named), columns));
    };
    notes.push(format!(
        "key read as a column to read: {} does not hold target's key, {} does; key is the column holding it, columns picks columns",
        repr_str(&named),
        repr_str(only)
    ));
    let columns = also(address, columns, named);
    Ok((address.clone(), Some(only.clone()), columns))
}

/// What a read's `key` was taken as: the address read, the key column a row by key is
/// looked up in, and the columns to read.
type Keyed = (TableAddress, Option<String>, Option<Vec<String>>);

/// `columns` with `name`: only where columns are picked (by `columns`, or by the address's
/// own); a whole row has it already.
fn also(address: &TableAddress, columns: Option<Vec<String>>, name: String) -> Option<Vec<String>> {
    if columns.is_none() && !matches!(address.selection().column(), Some(Column::Name(_))) {
        return None;
    }
    let mut columns = columns.unwrap_or_default();
    columns.push(name);
    Some(columns)
}

/// Whether every key `address` names is in column `key` (a column where one is twice holds
/// it too, and is refused as that).
fn finds(call: &BookCall<'_>, address: &TableAddress, key: &str) -> bool {
    match read_table(call.tables(), address, Some(key)) {
        // (a key near one of the column's is not in it)
        Ok(cells) => cells.selected.near.is_empty(),
        Err(error) => match error.kind {
            SourceErrorKind::NotFound { .. } => false,
            SourceErrorKind::Region(code) => code != "no_key",
            _ => true,
        },
    }
}

/// What a read of `table` says of the keys of its address no row has, each read as the one
/// near it: the rows, by position (never a key: cell content), the rest counted.
pub(super) fn near_note(table: &dyn NamesRows, near: &[NearKey]) -> Option<String> {
    const SHOWN: usize = 10;
    if near.is_empty() {
        return None;
    }
    let row = |k: &NearKey| table.row_text(Row::Position(u32::try_from(k.position).unwrap_or(u32::MAX)));
    let rows: Vec<String> = near.iter().take(SHOWN).map(row).collect();
    let more = match near.len().saturating_sub(SHOWN) {
        0 => String::new(),
        n => format!(" and {n} more"),
    };
    Some(format!(
        "no row has {} target's keys as given: read {}{more}, the only row whose key differs by leading zeros or a letter prefix alone",
        if near.len() == 1 { "one of" } else { "some of" },
        rows.join(", ")
    ))
}

/// The call made again without `field`, as the way out of a refusal at it.
fn without(call: &BookCall<'_>, field: &str, message: &str) -> ToolError {
    let mut arguments = call.arguments.clone();
    arguments.remove(field);
    let way_out = WayOut::call(TryCall {
        tool: call.tool.to_owned(),
        arguments,
        fill: Vec::new(),
    });
    ToolError::refusal(Refusal::InvalidArguments, message, way_out).at(field)
}

/// A sheet that holds no cells is refused at `target`, as 0.1's read refused it.
fn at_target(error: &SourceError, tool: ToolError) -> ToolError {
    match error.kind {
        SourceErrorKind::NoCells => tool.at("target"),
        _ => tool,
    }
}

/// Both ways to name `sheet`, as a result gives them.
pub(super) fn forms(sheet: &SheetEntry) -> Value {
    let mut out = Map::new();
    out.insert("name".into(), Value::from(sheet.name.as_str()));
    if let Some(id) = sheet.id.filter(|i| *i >= 0) {
        out.insert("id".into(), Value::from(id));
    }
    Value::Object(out)
}

/// A sheet's name as an address writes it.
fn written(name: &str) -> String {
    ooxml_sheets::address::quote_sheet(name).unwrap_or_else(|_| name.to_owned())
}

/// The sheet of an address, `Stock` of `Stock!F2`, as written.
fn own_sheet(address: &str) -> String {
    address.rsplit_once('!').map_or("", |(sheet, _)| sheet).to_owned()
}

fn intersect(area: Area, used: Area) -> Option<Area> {
    let first = Cell {
        row: area.first.row.max(used.first.row),
        column: area.first.column.max(used.first.column),
    };
    let last = Cell {
        row: area.last.row.min(used.last.row),
        column: area.last.column.min(used.last.column),
    };
    (first.row <= last.row && first.column <= last.column).then_some(Area { first, last })
}

fn overlaps(one: Area, two: Area) -> bool {
    !(one.last.row < two.first.row
        || two.last.row < one.first.row
        || one.last.column < two.first.column
        || two.last.column < one.first.column)
}

fn as_u32(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn as_usize(n: u32) -> usize {
    usize::try_from(n).unwrap_or(usize::MAX)
}

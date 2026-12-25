//! Owns: `xlsx_write_table` as xlsx-agent 0.1.43 serves a block at a cell (`tools/edit.py`
//! and `edit/tables.py`'s `write_table`): headers in the row at `at` and the rows below,
//! each row's cells read straight from the call's arguments (0.1's `_cell`: one value field,
//! `{}` and `""` a blank), at most the session's `cells_per_write` a call; the block refused, every problem
//! listed together before anything changes, where it holds a value or a formula (unless
//! `overwrite`), meets a table or a merged area, runs past the grid or meets a column
//! withheld from the model; then its cells written as `xlsx_set_cells` writes them, typed
//! ([`Writes`]: a date given Excel's format where its cell's would not show it), in one
//! step, the workbook given a shared-string table for its first text.
//!
//! With `table` (or a `name`), the block is made an Excel table ([`made`]): its headers then
//! required, named apart (case aside) and on one line, and a table with no rows given one
//! empty data row, as Excel gives one.
//!
//! `from: d:<id>` writes a session dataset's columns and rows instead of the call's
//! ([`from`]), at a cell or appended to a table.
//!
//! Rows appended to a table (`t:<table>`) are [`super::append`]'s.
//!
//! Must not: name a value, a text or a formula in a reply or a refusal.

use super::set_cells::{calculation, number_of, over_cells, shows_less, Given, Target, Writes};
use super::{edit_error, read_again, write_error, BookEdit, Head, Prepared};
use crate::args::{CellIn, Field, Member, TableRows, XlsxWriteTable};
use crate::call::BookCall;
use ooxml_base::pyfmt::repr_str;
use ooxml_base::pystr::casefold;
use ooxml_base::pystr::py_space;
use ooxml_sheets::address::{
    column_letters, format_cell, format_range, format_sheet, parse_address, Address, Kind, Span,
};
use ooxml_sheets::book::SheetEntry;
use ooxml_sheets::cells::{read_area, ValueType};
use ooxml_sheets::formula::typed::After;
use ooxml_sheets::write::with_shared_strings;
use ooxml_sheets::{Area, Cell, MAX_COLUMN, MAX_ROW};
use ooxml_tools::{Done, ErrorCode, Refusal, ToolError, ToolResult, TryCall, WayOut};
use serde_json::{Map, Value};

/// The value fields of a cell, one of which a row's cell gives (or none: a blank).
const VALUE_FIELDS: [&str; 7] = ["text", "number", "bool", "date", "formula", "blank", "markdown"];
/// The most problems one refusal lists (0.1's `MAX_LISTED`).
const MAX_LISTED: usize = 50;
/// The written reply's keys a block's reply carries (0.1's `TableWritten.as_dict`).
const WRITTEN_KEYS: [&str; 14] = [
    "written",
    "changed",
    "fixed_height",
    "invalid",
    "unchecked",
    "not_calculated",
    "more_not_calculated",
    "one_of_many",
    "one_of_many_cut",
    "other_value",
    "other_value_cut",
    "unknown_function",
    "unknown_function_cut",
    "calculation",
];
/// The codes 0.1 refuses on `at` rather than on `rows`.
const AT_CODES: [&str; 4] = ["bad_address", "not_empty", "table_overlap", "merged_cell"];
/// Where this module's internal errors say they came from.
const WHERE: &str = "tools-sheets:write_table";

/// `xlsx_write_table`'s handler.
pub fn xlsx_write_table(args: &XlsxWriteTable, call: &BookCall<'_>) -> ToolResult {
    write_table(args, call, true)
}

/// [`xlsx_write_table`], its cells planned by block or each by itself ([`Writes::by_block`]).
pub(super) fn write_table(args: &XlsxWriteTable, call: &BookCall<'_>, by_block: bool) -> ToolResult {
    match run(args, call, by_block) {
        Ok(result) => result,
        Err(error) => ToolResult::failed(error),
    }
}

fn run(args: &XlsxWriteTable, call: &BookCall<'_>, by_block: bool) -> Result<ToolResult, ToolError> {
    let mut notes = Vec::new();
    let (rows, headers) = match args.from_.as_deref().filter(|f| !f.is_empty()) {
        Some(source) => from::dataset_rows(call, source, args, &mut notes)?,
        None => (rows_of(args.rows.as_deref())?, args.headers.clone().unwrap_or_default()),
    };
    let at = args.at.trim_matches(py_space);
    let count = rows.iter().map(Vec::len).sum::<usize>() + headers.len();
    if let Some(error) = over_cells(call, count, "send the rest in another (at t:<table> appends)") {
        return Err(error.at("rows"));
    }
    if at.starts_with("t:") {
        return super::append::append(args, call, at, (rows, &headers), notes, by_block);
    }
    let width = if headers.is_empty() {
        rows.iter().map(Vec::len).max().unwrap_or(0)
    } else {
        headers.len()
    };
    withheld(call, at, width, rows.len() + usize::from(!headers.is_empty()))?;
    let Some(editor) = call.editor else {
        return Err(ToolError::internal("no editor for a workbook edit", WHERE));
    };
    let overwrite = args.overwrite.unwrap_or(false);
    // a name asks for a table (0.1: `as_table=bool(table) or bool(name)`, a name given too)
    let table = (args.table == Some(true) || args.name.is_some()).then(|| made::Asked {
        name: args.name.clone(),
        style: args.style.clone(),
    });
    let edit = WriteTable {
        at,
        headers,
        rows,
        table,
        overwrite,
        writes: Writes {
            replace_formulas: overwrite,
            typed: true,
            doc: call.doc,
            limit: call.limits.list_items,
            policies: call.policies,
            by_block,
        },
    };
    let edited = editor.run(&edit)?;
    let text = |key: &str| edited.out.get(key).and_then(Value::as_str).map(str::to_owned);
    let mut summary = format!("Wrote {}", text("range").unwrap_or_default());
    if let Some(table) = text("table") {
        summary = format!("{summary} as table {table}");
    }
    let mut done = Done::new(summary);
    if edited.changed {
        done.changed.push(call.doc.to_owned());
    }
    done.warnings = notes;
    done.warnings.extend(shows_less(&edited.out));
    done.data = Some(edited.out.into());
    Ok(ToolResult::done(done))
}

/// The rows' cells as taken (0.1's `_cell` and `_row`'s `""`): each one value, `None` a
/// blank.
pub(super) fn rows_of(given: Option<&TableRows>) -> Result<Vec<Vec<Option<Given>>>, ToolError> {
    let Some(rows) = given else {
        return Ok(Vec::new());
    };
    let mut out = Vec::with_capacity(rows.rows().len());
    for (r, row) in rows.rows().iter().enumerate() {
        let mut values = Vec::with_capacity(row.len());
        for (c, cell) in row.iter().enumerate() {
            values.push(cell_of(cell).map_err(|error| error.at(format!("rows[{r}][{c}]")))?);
        }
        out.push(values);
    }
    Ok(out)
}

/// One cell's value (0.1's `_cell`): none given, or `blank`, is a blank.
fn cell_of(cell: &CellIn) -> Result<Option<Given>, ToolError> {
    // the members that count, in 0.1's order of names (`blank: false` is none)
    let mut given = VALUE_FIELDS.iter().filter_map(|name| {
        let (field, member) = cell.members().iter().find(|(field, _)| field.name() == *name)?;
        (!(*field == Field::Blank && *member == Member::Bool(false))).then_some((*field, member))
    });
    let Some((field, member)) = given.next() else {
        return Ok(None);
    };
    let others = given.count();
    if others > 0 {
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            format!("give one of {} ({} given)", VALUE_FIELDS.join(", "), others + 1),
            WayOut::names(VALUE_FIELDS).unwrap_or_else(|| WayOut::one(Value::from("text"))),
        ));
    }
    Ok(match (field, member) {
        (Field::Blank, _) => None,
        (Field::Text, Member::Str(t)) if t.is_empty() => None,
        (Field::Date, Member::Str(t)) => Some(Given::Date(t.to_string(), None)),
        (Field::Formula, Member::Str(t)) => Some(Given::Formula(t.to_string())),
        (Field::Markdown, Member::Str(t)) => Some(Given::Markdown(t.to_string())),
        (_, Member::Str(t)) => Some(Given::Text(t.to_string())),
        (_, Member::Number(n)) => Some(number_of(n)),
        (_, Member::Bool(b)) => Some(Given::Bool(*b)),
    })
}

/// Refuse a block that meets a column the application withholds from the model (0.1's
/// `_withheld_block`): an `at` that names no sheet's cells is left to the edit.
fn withheld(call: &BookCall<'_>, at: &str, width: usize, height: usize) -> Result<(), ToolError> {
    let Ok(Address::Range(range)) = parse_address(at) else {
        return Ok(());
    };
    let Ok(sheet) = call.regions.sheet_of(call.book, range.sheet()) else {
        return Ok(());
    };
    if width == 0 || height == 0 {
        return Ok(());
    }
    let first = range.area().first;
    let last = (
        u64::from(first.row) + height as u64 - 1,
        u64::from(first.column) + width as u64 - 1,
    );
    let meets = call.regions.withheld(&sheet.name).iter().any(|area| {
        !(area.last.column < first.column
            || u64::from(area.first.column) > last.1
            || area.last.row < first.row
            || u64::from(area.first.row) > last.0)
    });
    if !meets {
        return Ok(());
    }
    Err(ToolError::refusal(
        Refusal::Refused,
        "the block meets columns withheld from you: they are not written here",
        WayOut::one(Value::from("describe")),
    )
    .at("at")
    .with_detail("code", Value::from("withheld")))
}

/// The block, worked out on the head (0.1's `write_table` at a cell).
struct WriteTable<'a> {
    at: &'a str,
    headers: Vec<String>,
    rows: Vec<Vec<Option<Given>>>,
    /// The table asked for, where one is.
    table: Option<made::Asked>,
    overwrite: bool,
    writes: Writes<'a>,
}

/// A refusal of the block itself (0.1's `EditError` from `write_table`): its code, its
/// detail, the cells or arguments it names.
pub(super) type Problem = (&'static str, String, Option<String>);

impl BookEdit for WriteTable<'_> {
    fn prepare(&self, head: &Head<'_>) -> Result<Prepared, ToolError> {
        let (sheet, origin) = self.origin(head)?;
        let label = format_sheet(Some(&sheet.name), sheet.id.and_then(|id| u32::try_from(id).ok()))
            .unwrap_or_else(|_| sheet.name.clone());
        let headers = self.headers(&label)?;
        let (area, width) = self.area(&label, origin, &headers)?;
        let text = !headers.is_empty()
            || self
                .rows
                .iter()
                .flatten()
                .any(|v| matches!(v, Some(Given::Text(_) | Given::Markdown(_))));
        let package = match text {
            true => with_shared_strings(head.package).map_err(sheets_error)?,
            false => None,
        };
        let mut problems = Vec::new();
        let table = match &self.table {
            Some(asked) => Some(asked.check(head, (sheet, &label), area, &mut problems)?),
            None => None,
        };
        problems.extend(block_problems(head, (sheet, &label), area, (!self.overwrite, None))?);
        if !problems.is_empty() {
            return Err(self.refused(&problems));
        }
        let base = package.unwrap_or_else(|| head.package.clone());
        let writer = Writes::writer(head, base.clone())?;
        let header: Vec<Given> = headers.into_iter().map(Given::Text).collect();
        let blank = Given::Blank;
        let targets = self.targets(sheet, origin, width, &header, &blank);
        let mut prepared = if targets.is_empty() {
            Prepared {
                out: nothing_written(head),
                package: None,
                reads: Vec::new(),
                carried: None,
            }
        } else {
            self.writes
                .prepare(
                    head,
                    writer,
                    |_, _| Ok(targets),
                    table.as_ref().map(|table| After {
                        name: &table.name,
                        sheet: &sheet.name,
                        area,
                        columns: &self.headers,
                    }),
                    |code, first| self.way_out(code, first),
                )
                .map_err(|error| {
                    // A refusal of the block names the argument it is about; 0.1's other
                    // failures (a workbook part it cannot read) name none.
                    if error.code() != ErrorCode::Refusal(Refusal::Refused) {
                        return error;
                    }
                    let code = error.details().get("code").and_then(Value::as_str).unwrap_or_default();
                    let field = field_of(code);
                    error.at(field)
                })?
        };
        if let Some(table) = &table {
            // the table part and the sheet's tableParts: the facts carried for the cells are
            // the sheet's no longer
            let written = prepared.package.take().unwrap_or(base);
            prepared.package = Some(table.made(&written, sheet, area, &self.headers)?);
            prepared.carried = None;
        }
        let name = table.as_ref().map(|t| t.name.as_str());
        prepared.out = self.reply(&label, (area, origin), (!header.is_empty(), name), &prepared.out);
        let tables = head.book.tables().map_err(sheets_error)?;
        prepared.reads.extend(sheet.part.iter().cloned());
        prepared
            .reads
            .extend(tables.iter().filter(|t| t.sheet == sheet.name).map(|t| t.part.clone()));
        prepared.reads.push(head.book.part().to_owned());
        prepared.reads.sort();
        prepared.reads.dedup();
        Ok(prepared)
    }
}

impl WriteTable<'_> {
    /// The block's area and width (0.1's checks in order: no columns, a row too long, no
    /// rows, past the grid's edge).
    fn area(&self, label: &str, origin: Cell, headers: &[String]) -> Result<(Area, usize), ToolError> {
        let width = if headers.is_empty() {
            self.rows.iter().map(Vec::len).max().unwrap_or(0)
        } else {
            headers.len()
        };
        if width == 0 {
            return Err(self.refused(&[(
                "bad_value",
                label.to_owned(),
                Some("no columns: give headers or rows".into()),
            )]));
        }
        if let Some((n, row)) = self.rows.iter().enumerate().find(|(_, row)| row.len() > width) {
            return Err(self.refused(&[(
                "bad_value",
                format!("rows[{n}]"),
                Some(format!("{} values for {width} columns", row.len())),
            )]));
        }
        // a table with no rows gets one empty data row, as Excel gives one
        let body = self.rows.len().max(usize::from(self.table.is_some()));
        let height = usize::from(!headers.is_empty()) + body;
        if height == 0 {
            return Err(self.refused(&[("bad_value", label.to_owned(), Some("no rows to write".into()))]));
        }
        let last_row = u64::from(origin.row) + height as u64 - 1;
        let last_column = u64::from(origin.column) + width as u64 - 1;
        let (Ok(row), Ok(column)) = (u32::try_from(last_row), u32::try_from(last_column)) else {
            return Err(self.past_grid(label, origin, height, width));
        };
        if row > MAX_ROW || column > MAX_COLUMN {
            return Err(self.past_grid(label, origin, height, width));
        }
        Ok((
            Area {
                first: origin,
                last: Cell { row, column },
            },
            width,
        ))
    }

    /// The cells the block writes, in order: the headers, then each row's values; a cell given
    /// no value only with `overwrite` (a short row's end included), as a blank.
    fn targets<'t>(
        &'t self,
        sheet: &'t SheetEntry,
        origin: Cell,
        width: usize,
        header: &'t [Given],
        blank: &'t Given,
    ) -> Vec<Target<'t>> {
        let mut targets = Vec::with_capacity(header.len() + self.rows.len() * width);
        for (offset, text) in (0u32..).zip(header) {
            let cell = Cell {
                row: origin.row,
                column: origin.column + offset,
            };
            targets.push(Target::block(targets.len(), sheet, cell, text));
        }
        let top = origin.row + u32::from(!header.is_empty());
        for (r, values) in (0u32..).zip(&self.rows) {
            for (c, value) in (0u32..).zip(values) {
                let given = match value {
                    Some(given) => given,
                    None if self.overwrite => blank,
                    None => continue,
                };
                let cell = Cell {
                    row: top + r,
                    column: origin.column + c,
                };
                targets.push(Target::block(targets.len(), sheet, cell, given));
            }
            if self.overwrite {
                // a short row ends in blanks, written over as the others
                for c in (0u32..).skip(values.len()).take(width - values.len()) {
                    let cell = Cell {
                        row: top + r,
                        column: origin.column + c,
                    };
                    targets.push(Target::block(targets.len(), sheet, cell, blank));
                }
            }
        }
        targets
    }

    /// The sheet and first cell `at` names (0.1's `_origin`): `Stock!B2`, never a bare cell.
    fn origin<'h>(&self, head: &Head<'h>) -> Result<(&'h SheetEntry, Cell), ToolError> {
        let text = self.at;
        let shown: String = text.chars().take(80).collect();
        if text.is_empty() {
            return Err(self.refused(&[("bad_address", String::new(), Some("origin is a cell, as B2".into()))]));
        }
        if !text.contains('!') {
            let detail = match Cell::parse(&text.replace('$', "")) {
                Ok(_) => "name the sheet, or give origin as Stock!B2",
                Err(_) => "origin is one cell, as B2",
            };
            let shown = if detail.starts_with("name") {
                String::new()
            } else {
                shown
            };
            return Err(self.refused(&[("bad_address", shown, Some(detail.into()))]));
        }
        let cell = match parse_address(text) {
            Ok(Address::Range(range)) if range.kind() == Kind::Cell => range.cell().map(|cell| (range, cell)),
            _ => None,
        };
        let Some((range, cell)) = cell else {
            return Err(self.refused(&[(
                "bad_address",
                shown,
                Some("origin is one cell, as B2 or Stock!B2".into()),
            )]));
        };
        let sheet = head
            .regions
            .sheet_of(head.book, range.sheet())
            .map_err(crate::refusals::source_error)?;
        Ok((sheet, cell))
    }

    /// The headers checked (0.1's `_headers`): each a text that is not empty; a table's
    /// required, each on one line and named apart from the others, case aside.
    fn headers(&self, label: &str) -> Result<Vec<String>, ToolError> {
        let table = self.table.is_some();
        if table && self.headers.is_empty() {
            return Err(self.refused(&[(
                "bad_value",
                label.to_owned(),
                Some("a table needs its headers: its columns' names".into()),
            )]));
        }
        let mut problems: Vec<Problem> = Vec::new();
        let mut seen: Vec<(String, usize)> = Vec::new();
        for (n, text) in self.headers.iter().enumerate() {
            let at = format!("headers[{n}]");
            if text.trim_matches(py_space).is_empty() {
                problems.push(("bad_value", at, Some("a header is text that is not empty".to_owned())));
                continue;
            }
            if table && (text.contains('\n') || text.contains('\r')) {
                problems.push(("bad_value", at, Some("a table's column name is one line".to_owned())));
                continue;
            }
            let folded = casefold(text);
            if let Some((_, first)) = seen.iter().find(|(f, _)| *f == folded).filter(|_| table) {
                let instead = repr_str(&format!("{text}2"));
                problems.push((
                    "bad_value",
                    at,
                    Some(format!(
                        "the same name as headers[{first}] (case aside): a table's columns are named apart, e.g. \
                         {instead}"
                    )),
                ));
                continue;
            }
            if !seen.iter().any(|(f, _)| *f == folded) {
                seen.push((folded, n));
            }
        }
        if !problems.is_empty() {
            return Err(self.refused(&problems));
        }
        Ok(self.headers.clone())
    }

    /// The refusal of `problems`, with this block's way out.
    fn refused(&self, problems: &[Problem]) -> ToolError {
        refused(problems, |code, first| self.way_out(code, first))
    }

    /// A block past the grid's last row or column refused.
    fn past_grid(&self, label: &str, origin: Cell, height: usize, width: usize) -> ToolError {
        let letters = column_letters(origin.column).unwrap_or_default();
        self.refused(&[(
            "bad_address",
            format_cell(label, origin.row, origin.column),
            Some(format!(
                "the block {height} rows by {width} columns from {letters}{} runs past the sheet's last row or \
                 column",
                origin.row
            )),
        )])
    }

    /// A refusal's way out: the same call writing over the cells, or the read of what the
    /// first problem names.
    fn way_out(&self, code: &str, first: &str) -> WayOut {
        if code == "not_empty" {
            let mut arguments = Map::new();
            arguments.insert("doc".into(), Value::from(self.writes.doc));
            arguments.insert("at".into(), Value::from(self.at));
            arguments.insert("overwrite".into(), Value::Bool(true));
            return WayOut::call(TryCall {
                tool: "xlsx_write_table".into(),
                arguments,
                fill: vec!["headers".into(), "rows".into()],
            });
        }
        if first.is_empty() || first.starts_with("headers[") || first.starts_with("rows[") {
            return read_again(self.writes.doc, "describe");
        }
        read_again(self.writes.doc, first)
    }

    /// The reply (0.1's `TableWritten.as_dict`): the range written, the rows, the header's
    /// range, and the written reply's counts and lists.
    fn reply(
        &self,
        label: &str,
        (area, origin): (Area, Cell),
        (header, table): (bool, Option<&str>),
        written: &Value,
    ) -> Value {
        let mut out = Map::new();
        out.insert(
            "range".into(),
            Value::from(format_range(label, Some(area), Span::Cells)),
        );
        out.insert("rows".into(), Value::from(self.rows.len()));
        if header {
            let row = Area {
                first: origin,
                last: Cell {
                    row: origin.row,
                    column: area.last.column,
                },
            };
            out.insert(
                "header".into(),
                Value::from(format_range(label, Some(row), Span::Cells)),
            );
        }
        if let Some(table) = table {
            out.insert("table".into(), Value::from(table));
        }
        if let Some(found) = written.as_object() {
            for (key, value) in found {
                if WRITTEN_KEYS.contains(&key.as_str()) {
                    out.insert(key.clone(), value.clone());
                }
            }
        }
        Value::Object(out)
    }
}

/// The reply of a block with no cell to write (0.1's `Written` of none, set_cells not run).
fn nothing_written(head: &Head<'_>) -> Value {
    let mut out = Map::new();
    out.insert("written".into(), Value::from(0));
    out.insert("changed".into(), Value::from(0));
    out.insert("calculation".into(), Value::from(calculation(head, 0)));
    Value::Object(out)
}

/// What a block over `area` of `sheet` (its label) meets (0.1's `_block_problems`): the tables
/// of its sheet (but the one whose part is `skip`) and the merged areas it meets, and, when
/// `empty`, its cells holding a value or a formula.
pub(super) fn block_problems(
    head: &Head<'_>,
    (sheet, label): (&SheetEntry, &str),
    area: Area,
    (empty, skip): (bool, Option<&str>),
) -> Result<Vec<Problem>, ToolError> {
    let mut problems = Vec::new();
    for table in head.book.tables().map_err(sheets_error)?.iter() {
        let own = skip == Some(table.part.as_str());
        let Some(found) = table
            .area
            .filter(|a| !own && table.sheet == sheet.name && meets(*a, area))
        else {
            continue;
        };
        problems.push((
            "table_overlap",
            format_range(label, Some(found), Span::Cells),
            Some(format!("table {} is there", table.name)),
        ));
    }
    let facts = head
        .sources
        .facts(head.book, sheet, head.settings)
        .map_err(|e| ToolError::internal(e.message, WHERE))?;
    for merged in facts.merges.iter().filter(|m| meets(**m, area)) {
        problems.push((
            "merged_cell",
            format_range(label, Some(*merged), Span::Cells),
            Some("a merged area is there: split it first (xlsx_format merge false)".into()),
        ));
    }
    if !empty {
        return Ok(problems);
    }
    // read as the streamed pass types the cells (0.1's `with_content`), only where the
    // sheet holds any: a strict sheet's too, which the writer does not open
    let Some(held) = facts.used.and_then(|used| overlap(used, area)) else {
        return Ok(problems);
    };
    let cells = read_area(head.book, sheet, held, head.settings).map_err(sheets_error)?;
    let holding = cells
        .rows
        .iter()
        .flatten()
        .flatten()
        .filter(|c| c.t != ValueType::Blank || c.formula.is_some());
    for found in holding.take(MAX_LISTED) {
        problems.push((
            "not_empty",
            format_cell(label, found.cell.row, found.cell.column),
            Some("it holds a value or a formula: overwrite=True writes over it".into()),
        ));
    }
    Ok(problems)
}

/// The refusal of `problems` (0.1's `_raise` and its tool layer): the first one's code,
/// detail and the cells of that code, every problem when there are several, with the
/// `way_out` of the first.
pub(super) fn refused(problems: &[Problem], way_out: impl FnOnce(&str, &str) -> WayOut) -> ToolError {
    let Some((code, first, detail)) = problems.first() else {
        return ToolError::internal("a refusal without a problem", WHERE);
    };
    let same: Vec<&str> = problems
        .iter()
        .filter(|(c, a, _)| c == code && !a.is_empty())
        .map(|(_, a, _)| a.as_str())
        .collect();
    let others = problems.iter().filter(|(c, _, _)| c != code).count();
    let mut detail = detail.clone();
    if others > 0 {
        let more = format!("{others} other problem(s)");
        detail = Some(match detail {
            Some(d) => format!("{d}; {more}"),
            None => more,
        });
    }
    let listed: Vec<(&str, &str)> = problems
        .iter()
        .take(MAX_LISTED)
        .map(|(c, a, _)| (*c, a.as_str()))
        .collect();
    edit_error(code, detail, &same, &listed, 0, &[], way_out(code, first)).at(field_of(code))
}

/// The argument a refusal of `code` is about (0.1's tool layer): `at`, or `rows`.
pub(super) fn field_of(code: &str) -> &'static str {
    if AT_CODES.contains(&code) {
        "at"
    } else {
        "rows"
    }
}

/// The cells areas `a` and `b` share; `None` where they share none.
fn overlap(a: Area, b: Area) -> Option<Area> {
    meets(a, b).then(|| Area {
        first: Cell {
            row: a.first.row.max(b.first.row),
            column: a.first.column.max(b.first.column),
        },
        last: Cell {
            row: a.last.row.min(b.last.row),
            column: a.last.column.min(b.last.column),
        },
    })
}

/// Whether two areas share a cell.
pub(super) fn meets(a: Area, b: Area) -> bool {
    !(a.last.row < b.first.row
        || b.last.row < a.first.row
        || a.last.column < b.first.column
        || b.last.column < a.first.column)
}

/// A library error as 0.1 answered it ([`write_error`]).
pub(super) fn sheets_error(error: ooxml_sheets::SheetsError) -> ToolError {
    write_error(error, WHERE)
}

mod from;
mod made;

#[cfg(test)]
mod tests;

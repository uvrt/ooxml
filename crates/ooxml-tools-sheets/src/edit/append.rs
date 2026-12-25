//! Owns: `xlsx_write_table` at `t:<table>` as xlsx-agent 0.1.43 serves it (`tools/edit.py`,
//! and `edit/tables.py`'s `append_rows` to a table): the rows written after the table's last
//! data row, each as `xlsx_set_cells` writes it ([`Writes`], typed); the table grown over them
//! (its `ref`, and its AutoFilter's less a totals row); its calculated columns
//! (`calculatedColumnFormula`) filled into each new cell a row leaves blank; each new cell given
//! the format of the cell above it where it has none of its own; a totals row moved down below
//! the new rows, its cells as they were. Measured by 0.1 (Excel for Mac 16.106, 2026-11-08): a
//! value typed below a table grows it, gives each new cell the format above it and fills the
//! calculated columns; a table resized with a totals row keeps it last, its formulas as they
//! were.
//!
//! Refused, every problem listed together, before anything changes: a table on a protected
//! sheet (Excel neither grows nor resizes one there, measured 2026-11-09), rows the table grows
//! into that hold a value or a formula or meet a merged area or another table, a totals row
//! something refers to by address (its own formulas, every worksheet's and every defined
//! name's) or that the host's policy does not let move. Headers, `table`, `name`, `style` and
//! `overwrite` are for a new block: ignored, with a note.
//!
//! Must not: insert rows or move anything but the totals row; name a value, a text or a
//! formula in a reply or a refusal.

use super::guards::Guards;
use super::set_cells::{shows_less, Given, Target, Writes};
use super::write_table::{block_problems, field_of, refused, sheets_error, Problem};
use super::{edit_error, read_again, BookEdit, Head, Prepared, MAX_LISTED};
use crate::args::XlsxWriteTable;
use crate::call::BookCall;
use ooxml_base::pyfmt::repr_str;
use ooxml_base::pystr::casefold;
use ooxml_base::pystr::py_space;
use ooxml_sheets::address::{format_cell, format_range, format_sheet, Span};
use ooxml_sheets::book::{SheetEntry, Table};
use ooxml_sheets::formula::typed::After;
use ooxml_sheets::source::{by_address, referring};
use ooxml_sheets::write::{with_shared_strings, CellWrite};
use ooxml_sheets::{Area, Cell, WorkbookWriter, MAX_ROW};
use ooxml_tools::{Done, ErrorCode, Refusal, ToolError, ToolResult, TryCall, WayOut};
use serde_json::{Map, Value};

/// The written reply's keys an append's reply carries (0.1's `Appended.as_dict`).
const WRITTEN_KEYS: [&str; 13] = [
    "written",
    "changed",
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
/// Where this module's internal errors say they came from.
const WHERE: &str = "tools-sheets:append";

/// `xlsx_write_table` at `t:<table>` (`at`, its spaces taken off): `rows` appended, the call's
/// `headers` (a dataset's columns, with `from`) ignored; `notes` the call's so far.
pub(super) fn append(
    args: &XlsxWriteTable,
    call: &BookCall<'_>,
    at: &str,
    (rows, headers): (Vec<Vec<Option<Given>>>, &[String]),
    mut notes: Vec<String>,
    by_block: bool,
) -> Result<ToolResult, ToolError> {
    if !headers.is_empty() {
        notes.push("headers ignored: the table's columns name its cells".to_owned());
    }
    let given = |text: &Option<String>| text.as_ref().is_some_and(|t| !t.is_empty());
    if args.table == Some(true) || given(&args.name) || given(&args.style) || args.overwrite == Some(true) {
        notes.push("table, name, style and overwrite are for a new block; ignored when appending".to_owned());
    }
    withheld_table(call, at)?;
    let Some(editor) = call.editor else {
        return Err(ToolError::internal("no editor for a workbook edit", WHERE));
    };
    let edit = Append {
        at,
        rows,
        writes: Writes {
            replace_formulas: false,
            typed: true,
            doc: call.doc,
            limit: call.limits.list_items,
            policies: call.policies,
            by_block,
        },
    };
    let edited = editor.run(&edit)?;
    let text = |key: &str| {
        edited
            .out
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let count = edited.out.get("rows").and_then(Value::as_u64).unwrap_or_default();
    let mut done = Done::new(format!(
        "Appended {count} row(s) to {}: {}",
        text("table"),
        text("range")
    ));
    // the table grows whatever its cells: the workbook changed (0.1's `changed`)
    done.changed.push(call.doc.to_owned());
    done.warnings = notes;
    done.warnings.extend(shows_less(&edited.out));
    done.data = Some(edited.out.into());
    Ok(ToolResult::done(done))
}

/// Refuse appending to a table with a column the application withholds from the model (0.1's
/// `_withheld_table`).
fn withheld_table(call: &BookCall<'_>, at: &str) -> Result<(), ToolError> {
    let wanted = casefold(at.get(2..).unwrap_or_default().trim_matches(py_space));
    let tables = call.book.tables().map_err(sheets_error)?;
    for table in tables.iter().filter(|t| casefold(&t.name) == wanted) {
        let Some(area) = table.area else { continue };
        let hidden = call.regions.withheld(&table.sheet);
        if hidden
            .iter()
            .any(|h| !(h.last.column < area.first.column || h.first.column > area.last.column))
        {
            return Err(ToolError::refusal(
                Refusal::Refused,
                "the table has columns withheld from you: rows are not appended to it here",
                WayOut::one(Value::from("describe")),
            )
            .at("at")
            .with_detail("code", Value::from("withheld")));
        }
    }
    Ok(())
}

/// Rows appended to a table, worked out on the head (0.1's `append_rows` and `_append_table`).
struct Append<'a> {
    at: &'a str,
    rows: Vec<Vec<Option<Given>>>,
    writes: Writes<'a>,
}

/// Where a table lies and what it grows by, worked out before anything is written.
struct Growth<'h> {
    table: &'h Table,
    sheet: &'h SheetEntry,
    label: String,
    /// The table's area before, and after.
    area: Area,
    grown: Area,
    /// The first new row, and how many.
    first_new: u32,
    count: u32,
    /// The totals rows before they move down, and how many.
    totals: Option<Area>,
    totals_rows: u32,
}

impl BookEdit for Append<'_> {
    fn prepare(&self, head: &Head<'_>) -> Result<Prepared, ToolError> {
        if self.rows.is_empty() {
            let shown: String = self.at.chars().take(80).collect();
            return Err(self.refused(&[("bad_value", shown, Some("rows is a list of rows, at least one".into()))]));
        }
        if head.book.strict() {
            // as set_cells' plan, before a cell is read
            return Err(edit_error(
                "strict",
                None,
                &[],
                &[],
                0,
                &[],
                read_again(self.writes.doc, "describe"),
            )
            .at("rows"));
        }
        let tables = head.book.tables().map_err(sheets_error)?;
        let table = self.table(&tables)?;
        let growth = self.growth(head, table)?;
        let text = self
            .rows
            .iter()
            .flatten()
            .any(|v| matches!(v, Some(Given::Text(_) | Given::Markdown(_))));
        let package = match text {
            true => with_shared_strings(head.package).map_err(sheets_error)?,
            false => None,
        };
        let mut writer = Writes::writer(head, package.unwrap_or_else(|| head.package.clone()))?;
        let mut guards = None;
        let problems = self.problems(head, &growth, &mut writer, &mut guards)?;
        if !problems.is_empty() {
            return Err(refused(&problems, |code, first| self.way_out(code, first, &growth)));
        }
        let calculated: Vec<(usize, Given)> = head
            .book
            .calculated_columns(table)
            .map_err(sheets_error)?
            .into_iter()
            .map(|(n, text)| (n, Given::ColumnFormula(text)))
            .collect();
        let (targets, filled) = self.targets(&growth, &calculated);
        let guarded = match guards {
            Some(guards) => guards,
            None => Guards::new(head, self.writes.policies, self.writes.doc)?,
        };
        let prepared = self
            .writes
            .prepare(
                head,
                writer,
                |writer, _| {
                    self.make_room(writer, &growth, &guarded)?;
                    Ok(targets)
                },
                Some(After {
                    name: &table.name,
                    sheet: &table.sheet,
                    area: growth.grown,
                    columns: &table.columns,
                }),
                |code, first| self.way_out(code, first, &growth),
            )
            .map_err(|error| {
                if error.code() != ErrorCode::Refusal(Refusal::Refused) {
                    return error;
                }
                let code = error.details().get("code").and_then(Value::as_str).unwrap_or_default();
                let field = field_of(code);
                error.at(field)
            })?;
        let out = self.reply(&growth, &filled, &prepared.out);
        let reads = Self::reads(head, &growth, prepared.reads);
        Ok(Prepared { out, reads, ..prepared })
    }
}

impl Append<'_> {
    /// The table `at` names (0.1's `_target`), by its name as Excel compares names (the last of
    /// two that compare equal, as 0.1's lookup keeps it).
    fn table<'t>(&self, tables: &'t [Table]) -> Result<&'t Table, ToolError> {
        let given = self.at.get(2..).unwrap_or_default();
        let wanted = casefold(given.trim_matches(py_space));
        let Some(table) = tables.iter().rev().find(|t| casefold(&t.name) == wanted) else {
            let names: Vec<String> = tables.iter().take(50).map(|t| repr_str(&t.name)).collect();
            let shown: String = self.at.chars().take(80).collect();
            return Err(self.refused(&[(
                "bad_address",
                shown,
                Some(format!(
                    "no table {}; the tables are [{}]",
                    repr_str(given),
                    names.join(", ")
                )),
            )]));
        };
        if table.area.is_none() || table.kind != "worksheet" {
            return Err(self.refused(&[(
                "bad_address",
                table.name.clone(),
                Some(format!(
                    "table {} cannot be grown here (its ref is not a range, or it is a query or XML table)",
                    table.name
                )),
            )]));
        }
        Ok(table)
    }

    /// Where `table` grows (0.1's `_append_table` before its problems): each row no wider than
    /// the table, and the table not past the sheet's last row.
    fn growth<'h>(&self, head: &Head<'h>, table: &'h Table) -> Result<Growth<'h>, ToolError> {
        let area = table
            .area
            .ok_or_else(|| ToolError::internal("a table without its area", WHERE))?;
        let sheet = head
            .book
            .sheets()
            .iter()
            .find(|s| s.name == table.sheet)
            .ok_or_else(|| ToolError::internal("a table's sheet is not the workbook's", WHERE))?;
        let label = format_sheet(Some(&sheet.name), sheet.id.and_then(|id| u32::try_from(id).ok()))
            .unwrap_or_else(|_| sheet.name.clone());
        let width = area.columns() as usize;
        if let Some((n, row)) = self.rows.iter().enumerate().find(|(_, row)| row.len() > width) {
            return Err(self.refused(&[(
                "bad_value",
                format!("rows[{n}]"),
                Some(format!("{} values for {width} columns", row.len())),
            )]));
        }
        let count = u32::try_from(self.rows.len()).unwrap_or(u32::MAX);
        let Some(last) = area.last.row.checked_add(count).filter(|row| *row <= MAX_ROW) else {
            return Err(self.refused(&[(
                "bad_address",
                format_range(&label, Some(area), Span::Cells),
                Some("the table would grow past the sheet's last row".into()),
            )]));
        };
        let totals_rows = u32::try_from(table.totals_rows.clamp(0, i64::from(area.rows()))).unwrap_or(0);
        let first_new = area.last.row - totals_rows + 1;
        let totals = (totals_rows > 0).then_some(Area {
            first: Cell {
                row: first_new,
                column: area.first.column,
            },
            last: area.last,
        });
        Ok(Growth {
            table,
            sheet,
            label,
            area,
            grown: Area {
                first: area.first,
                last: Cell {
                    row: last,
                    column: area.last.column,
                },
            },
            first_new,
            count,
            totals,
            totals_rows,
        })
    }

    /// The cells the rows write, row by row (0.1's items): each value given, or in a
    /// calculated column a row leaves blank its formula; and the calculated columns filled,
    /// by name, each once.
    fn targets<'t>(&'t self, growth: &Growth<'t>, calculated: &'t [(usize, Given)]) -> (Vec<Target<'t>>, Vec<&'t str>) {
        let width = growth.area.columns() as usize;
        let mut filled: Vec<&str> = Vec::new();
        let mut targets = Vec::new();
        for (r, values) in (0u32..).zip(&self.rows) {
            for (c, column) in (0..width).zip(growth.area.first.column..) {
                let cell = Cell {
                    row: growth.first_new + r,
                    column,
                };
                let given = match values.get(c).and_then(Option::as_ref) {
                    Some(given) => given,
                    None => match calculated.iter().find(|(n, _)| *n == c) {
                        Some((_, formula)) => {
                            let name = growth.table.columns.get(c).map_or("", String::as_str);
                            if !filled.contains(&name) {
                                filled.push(name);
                            }
                            formula
                        }
                        None => continue,
                    },
                };
                targets.push(Target::block(targets.len(), growth.sheet, cell, given));
            }
        }
        (targets, filled)
    }

    /// The parts an append's outcome rests on: the written's, the sheet's and the table's,
    /// every worksheet's where a totals row's referrers were read, and the workbook's.
    fn reads(head: &Head<'_>, growth: &Growth<'_>, mut reads: Vec<String>) -> Vec<String> {
        reads.extend(growth.sheet.part.iter().cloned());
        reads.push(growth.table.part.clone());
        if growth.totals.is_some() {
            reads.extend(head.book.sheets().iter().filter_map(|s| s.part.clone()));
        }
        reads.push(head.book.part().to_owned());
        reads.sort();
        reads.dedup();
        reads
    }

    /// The rows below the table it grows into.
    fn below(growth: &Growth<'_>) -> Area {
        Area {
            first: Cell {
                row: growth.area.last.row + 1,
                column: growth.area.first.column,
            },
            last: growth.grown.last,
        }
    }

    /// Every problem of the append, in 0.1's order: the sheet's protection, what lies below
    /// the table, then its totals row: a formula of its own by address, a cell the policy does
    /// not let move, and what refers to it by address. `guards` keeps the policies resolved.
    fn problems(
        &self,
        head: &Head<'_>,
        growth: &Growth<'_>,
        writer: &mut WorkbookWriter,
        guards: &mut Option<Guards>,
    ) -> Result<Vec<Problem>, ToolError> {
        let (sheet, label, area) = (growth.sheet, growth.label.as_str(), growth.area);
        let below = Self::below(growth);
        let mut problems = Vec::new();
        let facts = head
            .sources
            .facts(head.book, sheet, head.settings)
            .map_err(|e| ToolError::internal(e.message, WHERE))?;
        if facts.protected {
            problems.push((
                "protected",
                format_range(label, Some(area), Span::Cells),
                Some(format!(
                    "a table does not grow on a protected sheet (Excel neither grows it from a row typed below it nor \
                     resizes it there): unprotect the sheet, or write the rows below it as a range, {}, outside the \
                     table",
                    format_range(label, Some(below), Span::Cells)
                )),
            ));
        }
        problems.extend(block_problems(
            head,
            (sheet, label),
            below,
            (true, Some(growth.table.part.as_str())),
        )?);
        let Some(totals) = growth.totals else {
            return Ok(problems);
        };
        let guarded = guards.insert(Guards::new(head, self.writes.policies, self.writes.doc)?);
        let part = sheet.part.as_deref().unwrap_or_default();
        for cell in totals.cells() {
            let at = format_cell(label, cell.row, cell.column);
            let content = writer.content(sheet.stored_name(), cell).map_err(sheets_error)?;
            if content.formula.as_deref().is_some_and(by_address) {
                problems.push((
                    "totals_referenced",
                    at.clone(),
                    Some(
                        "a totals cell's formula refers to cells by address, which would not take in the new rows"
                            .into(),
                    ),
                ));
            }
            let moved = Cell {
                row: cell.row + growth.count,
                ..cell
            };
            if !(guarded.writable(part, cell) && guarded.writable(part, moved)) {
                problems.push(("not_writable", at, Some("the totals row moves down".into())));
            }
        }
        for address in referring(head.book, head.sources, sheet, totals, MAX_LISTED).map_err(sheets_error)? {
            problems.push((
                "totals_referenced",
                address,
                Some("it refers to the totals row by address, which would not follow the row down".into()),
            ));
        }
        Ok(problems)
    }

    /// The table made room for its new rows, before they are written (0.1's `_append_table`
    /// in its batch): the totals row moved down, each new cell without a format of its own given
    /// the one above it (the last data row's), and the table grown.
    fn make_room(&self, writer: &mut WorkbookWriter, growth: &Growth<'_>, guards: &Guards) -> Result<(), ToolError> {
        let name = growth.sheet.stored_name();
        let columns = growth.area.first.column..=growth.area.last.column;
        if let Some(totals) = growth.totals {
            for row in (totals.first.row..=totals.last.row).rev() {
                for column in columns.clone() {
                    let to = Cell {
                        row: row + growth.count,
                        column,
                    };
                    writer.move_cell(name, Cell { row, column }, to).map_err(sheets_error)?;
                }
            }
            writer.invalidate_calculation();
        }
        let header_rows = u32::try_from(growth.table.header_rows.max(0)).unwrap_or(0);
        let last_data = growth.first_new - 1;
        let mut styled = Vec::new();
        if i64::from(last_data) > i64::from(growth.area.first.row) + i64::from(header_rows) - 1 {
            for row in growth.first_new..growth.first_new + growth.count {
                for column in columns.clone() {
                    let above = writer
                        .style(name, Cell { row: last_data, column }, false)
                        .map_err(sheets_error)?;
                    let at = Cell { row, column };
                    if above != 0 && writer.style(name, at, false).map_err(sheets_error)? == 0 {
                        styled.push((at, above));
                    }
                }
            }
        }
        let part = growth.sheet.part.as_deref().unwrap_or_default();
        for (at, above) in styled {
            if !guards.writable(part, at) {
                // 0.1's editor asks the policy of each formatted cell as it writes it
                let address = format_cell(&growth.label, at.row, at.column);
                return Err(edit_error(
                    "not_writable",
                    None,
                    &[&address],
                    &[],
                    0,
                    &[],
                    read_again(self.writes.doc, &address),
                )
                .at("rows"));
            }
            if writer
                .write(name, at, &CellWrite::Blank, Some(above))
                .map_err(sheets_error)?
            {
                writer.invalidate_calculation();
            }
        }
        writer
            .grow_table(&growth.table.part, growth.grown, growth.totals_rows)
            .map_err(sheets_error)
    }

    /// The refusal of `problems`, with an append's way out.
    fn refused(&self, problems: &[Problem]) -> ToolError {
        refused(problems, |code, first| self.way_out_of(code, first, None))
    }

    fn way_out(&self, code: &str, first: &str, growth: &Growth<'_>) -> WayOut {
        self.way_out_of(code, first, Some(growth))
    }

    /// A refusal's way out: on a protected sheet, the rows written below the table as a range;
    /// otherwise the read of the cell the first problem names, or of the workbook.
    fn way_out_of(&self, code: &str, first: &str, growth: Option<&Growth<'_>>) -> WayOut {
        if let (Some(growth), "protected") = (growth, code) {
            let below = Self::below(growth);
            let mut arguments = Map::new();
            arguments.insert("doc".into(), Value::from(self.writes.doc));
            arguments.insert(
                "at".into(),
                Value::from(format_cell(&growth.label, below.first.row, below.first.column)),
            );
            return WayOut::call(TryCall {
                tool: "xlsx_write_table".into(),
                arguments,
                fill: vec!["rows".into()],
            });
        }
        if first.contains('!') && !first.starts_with("name ") {
            return read_again(self.writes.doc, first);
        }
        read_again(self.writes.doc, "describe")
    }

    /// The reply (0.1's `Appended.as_dict`): the rows' range, how many, the table and its range
    /// after, its totals row's new place, the calculated columns filled, then the written
    /// reply's counts and lists.
    fn reply(&self, growth: &Growth<'_>, filled: &[&str], written: &Value) -> Value {
        let label = growth.label.as_str();
        let rows = Area {
            first: Cell {
                row: growth.first_new,
                column: growth.area.first.column,
            },
            last: Cell {
                row: growth.first_new + growth.count - 1,
                column: growth.area.last.column,
            },
        };
        let mut out = Map::new();
        out.insert(
            "range".into(),
            Value::from(format_range(label, Some(rows), Span::Cells)),
        );
        out.insert("rows".into(), Value::from(self.rows.len()));
        out.insert("table".into(), Value::from(growth.table.name.as_str()));
        out.insert(
            "table_range".into(),
            Value::from(format_range(label, Some(growth.grown), Span::Cells)),
        );
        if let Some(totals) = growth.totals {
            let moved = Area {
                first: Cell {
                    row: totals.first.row + growth.count,
                    column: totals.first.column,
                },
                last: growth.grown.last,
            };
            out.insert(
                "totals".into(),
                Value::from(format_range(label, Some(moved), Span::Cells)),
            );
        }
        if !filled.is_empty() {
            out.insert("filled".into(), Value::from(filled.to_vec()));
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

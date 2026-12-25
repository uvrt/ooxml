//! Owns: `xlsx_set_cells` as xlsx-agent 0.1.43 serves it (`tools/edit.py` and
//! `edit/cells.py`): each item's one value checked, every cell planned against its sheet's
//! guards (a formula, an array formula or data table, a merged area's other cells, a table's
//! header, a cell named twice, a column withheld from the model) and the call's
//! expectations and `revision`, every refusal before anything changes; then the cells
//! written in one step, a shared formula's master handed to its next member, every
//! formula's cached value invalidated (`fullCalcOnLoad`, the calculation chain dropped),
//! and the reply: the cells with their old types, counts, data validations not met.
//!
//! Dates, dates and times and times of day (`date`, with an optional `format`) are written as
//! their serials, the cell given Excel's format for a typed one where Excel gives one
//! ([`super::dated`]); Markdown as rich text runs, or plain text when nothing is marked, a
//! text with a line break given a format that wraps it, and a row of a fixed height listed
//! (`fixed_height`: Excel keeps the height, measured).
//!
//! Before its value, each cell meets the call's [`Guards`]: a protected sheet's locked cells,
//! a declared table's free capacity rows and the host's write policies.
//!
//! A value by key (`t:stock/Kettle/Qty`) is written in the row whose key cell holds the key
//! now; a key no row has starts a new row in its table's capacity, in the free row the item
//! names (`row`), its key cell written with the key ([`super::keys`]). The reply lists the
//! new rows' key cells (`new_rows`).
//!
//! Must not: name a value, a text or a formula in a reply or a refusal.

use super::checked::{check, Bounds, Checked, Found};
use super::dated::{self, Dated, Moment, DATE_TIME, SHORT_DATE, TIME_MINUTES, TIME_SECONDS};
use super::guards::Guards;
use super::keys::{
    is_keyed, row_address, value_by_key, Allocate, Allocation, Keys, NewCell, NewRow, Resolved, TableKey,
};
use super::{edit_error, read_again, write_error, BookEdit, Head, Prepared, Refusals};
use crate::args::{CellItem, SetCellsExpect, XlsxSetCells};
use crate::call::BookCall;
use crate::markdown::cell_runs;
use crate::read::list_said;
use crate::refusals::source_error;
use notes::NoteItem;
use ooxml_base::pystr::py_space;
use ooxml_formula::{shift, tokens, TokenKind};
use ooxml_markdown::runs::{plain, Run};
use ooxml_sheets::address::{format_cell, parse_address, quote_sheet, Address, Kind};
use ooxml_sheets::book::{
    decode_xstring, encode_xstring, needs_xstring, BuiltinFormats, DefinedName, NumberFormat, SheetEntry, Styles, Table,
};
use ooxml_sheets::calculated::Serving;
use ooxml_sheets::cells::{day_serial, is_real_day, read_area, CellData, ValueType};
use ooxml_sheets::config::WritePolicy;
use ooxml_sheets::formula::spills::{shows, Shows};
use ooxml_sheets::formula::typed::{After, Tables};
use ooxml_sheets::source::{SourceErrorKind, Uncalculated, ValidationRule};
use ooxml_sheets::write::RichRun;
use ooxml_sheets::write::{CellContent, CellWrite, NumberFormatRef, RowCell, MAX_TEXT};
use ooxml_sheets::{Area, Cell, SheetsError, Value as Held, WorkbookWriter};
use ooxml_tools::{Done, Failure, Refusal, ToolError, ToolResult, WayOut};
use serde_json::{Map, Number, Value};
use std::borrow::Cow;
use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

/// The refusal of a write of `count` cells past the session's `cells_per_write` (5,000 the
/// model's default, an application's own where it raised it: round 63, R3.9), refused before
/// anything is read or written; `None` within it.
pub(super) fn over_cells(call: &BookCall<'_>, count: usize, way: &str) -> Option<ToolError> {
    let most = call.limits.cells_per_write;
    (count > most).then(|| {
        ToolError::failure(
            Failure::Limit,
            format!("{} cells; at most {} a call: {way}", thousands(count), thousands(most)),
        )
        .with_limit(most, count)
        .with_detail("setting", Value::from("max_cells_per_write"))
    })
}
/// The value fields of a cell, exactly one of which an item gives.
const VALUE_FIELDS: [&str; 7] = ["text", "number", "bool", "date", "formula", "blank", "markdown"];
/// Where this module's internal errors say they came from.
const WHERE: &str = "tools-sheets:set_cells";

/// One item's value, as the call gives it.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Given {
    Blank,
    Text(String),
    Number(f64),
    /// A whole number past 2^53, as JSON gave it.
    Inexact,
    Bool(bool),
    Formula(String),
    /// A table's calculated column formula, filled into a new row: written as the table
    /// holds it, unchecked (0.1's ooxml-edit `Formula`).
    ColumnFormula(String),
    /// A date as given, with the format given for it.
    Date(String, Option<String>),
    Markdown(String),
    /// A date read.
    Moment(Moment),
    /// Rich text's runs.
    Rich(Vec<Run>),
    /// A dataset's value of a kind no cell holds, its kind as named (`a Decimal`): refused.
    Unheld(String),
}

/// One item's expectation: a type (`blank` for `empty`) and the value as shown.
#[derive(Debug, Clone, PartialEq, Default)]
struct Expect {
    kind: Option<&'static str>,
    shown: Option<String>,
}

/// One item, checked for its form.
#[derive(Debug, Clone)]
struct Item {
    address: String,
    given: Given,
    expect: Option<Expect>,
}

/// One cell's write, planned.
#[derive(Debug, Clone)]
struct Planned {
    /// The sheet's name as an address gives it (quoted where it must be), shared by the
    /// call's cells of the sheet: the cell's label ([`Planned::label`]) is made only where a
    /// reply or a refusal names it.
    shown: Arc<str>,
    /// The sheet's name as stored and its part, shared by the call's cells of the sheet.
    sheet: Arc<str>,
    part: Arc<str>,
    cell: Cell,
    value: Given,
    old: &'static str,
    style: Option<u32>,
    /// A date's format to give the cell (Excel's for a typed one, or the call's).
    format: Option<NumberFormatRef>,
    /// Text with a line break: the cell is given a format that wraps it.
    wrap: bool,
    release: bool,
    /// A new row's key cell.
    new_row: bool,
}

impl Planned {
    /// The cell's address as a reply names it: `Stock!D10`.
    fn label(&self) -> String {
        Place::new(&self.shown, self.cell).label()
    }

    /// Whether the cell is given one of Excel's formats with a time of day.
    fn timed(&self) -> bool {
        let times = [DATE_TIME, TIME_MINUTES, TIME_SECONDS];
        matches!(self.format, Some(NumberFormatRef::Id(id)) if times.contains(&id))
    }
}

/// A cell being planned, as a refusal names it: its label made only when one does.
#[derive(Debug, Clone, Copy)]
struct Place<'a> {
    shown: &'a str,
    cell: Cell,
}

impl<'a> Place<'a> {
    fn new(shown: &'a str, cell: Cell) -> Place<'a> {
        Place { shown, cell }
    }

    /// `Stock!D10`.
    fn label(&self) -> String {
        format_cell(self.shown, self.cell.row, self.cell.column)
    }
}

/// `xlsx_set_cells`'s handler.
pub fn xlsx_set_cells(args: &XlsxSetCells, call: &BookCall<'_>) -> ToolResult {
    set_cells(args, call, true)
}

/// [`xlsx_set_cells`], its cells planned by block or each by itself ([`Writes::by_block`]).
pub(super) fn set_cells(args: &XlsxSetCells, call: &BookCall<'_>, by_block: bool) -> ToolResult {
    match run(args, call, by_block) {
        Ok(result) => result,
        Err(error) => ToolResult::failed(error),
    }
}

fn run(args: &XlsxSetCells, call: &BookCall<'_>, by_block: bool) -> Result<ToolResult, ToolError> {
    rows_in_range(args)?;
    if let Some(error) = over_cells(call, args.cells.len(), "send the rest in another") {
        return Err(error.at("cells"));
    }
    let (items, notes) = items_and_notes(args)?;
    withheld(call, &items, &notes)?;
    let allocate = allocated(args)?;
    let Some(editor) = call.editor else {
        return Err(ToolError::internal("no editor for a workbook edit", WHERE));
    };
    let edit = SetCells {
        items,
        notes,
        allocate,
        revision: args.revision,
        writes: Writes {
            replace_formulas: args.replace_formulas.unwrap_or(false),
            typed: false,
            doc: call.doc,
            limit: call.limits.list_items,
            policies: call.policies,
            by_block,
        },
    };
    let edited = editor.run(&edit)?;
    let data = edited.out;
    let written = data.get("written").and_then(Value::as_u64).unwrap_or(0);
    let changed = data.get("changed").and_then(Value::as_u64).unwrap_or(0);
    let mut summary = format!("Wrote {written} cell(s) ({changed} changed)");
    if changed > 0 {
        summary.push_str("; formula caches invalidated");
    }
    if let Some(notes) = data.get("notes").and_then(Value::as_object) {
        summary.push_str(&notes_said(notes));
    }
    let mut done = Done::new(summary);
    if let Some(fixed) = data.get("fixed_height").and_then(Value::as_array) {
        done.warnings.push(format!(
            "{} cell(s) with line breaks are in rows of a fixed height (fixed_height): Excel keeps the height, so \
             lines past it are hidden until the row is fitted",
            fixed.len()
        ));
    }
    if let Some(invalid) = data.get("invalid").and_then(Value::as_array) {
        done.warnings.push(format!(
            "{} cell(s) now hold a value their data validation does not allow (invalid): written as asked; \
             Excel marks such cells only when asked to circle invalid data",
            invalid.len()
                + data
                    .get("invalid_cut")
                    .and_then(Value::as_u64)
                    .map_or(0, |n| n as usize)
        ));
    }
    done.warnings.extend(shows_less(&data));
    if edited.changed {
        done.changed.push(call.doc.to_owned());
    }
    done.data = Some(data.into());
    Ok(ToolResult::done(done))
}

/// The call's items with a value, and its notes (a note by a cell's address only).
fn items_and_notes(args: &XlsxSetCells) -> Result<(Vec<Item>, Vec<NoteItem>), ToolError> {
    let mut items = Vec::with_capacity(args.cells.len());
    let mut notes = Vec::new();
    for (index, item) in args.cells.iter().enumerate() {
        if let Some(comment) = &item.comment {
            if is_keyed(&item.address) {
                return Err(ToolError::refusal(
                    Refusal::InvalidArguments,
                    "a comment is written on a cell by its address, as Stock!B3: read the key's cell first",
                    WayOut::one(Value::from("Stock!B3")),
                )
                .at(format!("cells[{index}].comment")));
            }
            notes.push(NoteItem::of(&item.address, comment));
        }
        if let Some(found) = item_of(item, index)? {
            items.push(found);
        }
    }
    Ok((items, notes))
}

/// The summary's word on the notes written: how many added, replaced and removed.
fn notes_said(notes: &Map<String, Value>) -> String {
    let count = |name: &str| {
        notes.get(name).and_then(Value::as_array).map_or(0, Vec::len)
            + notes
                .get(&format!("{name}_cut"))
                .and_then(Value::as_u64)
                .map_or(0, |n| usize::try_from(n).unwrap_or(usize::MAX))
    };
    format!(
        "; notes: {} added, {} replaced, {} removed",
        count("added"),
        count("replaced"),
        count("removed")
    )
}

/// `n` with thousands separators (Python's `{n:,}`).
pub(super) fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// One item checked for its form (0.1's `_address`, `_value`, `_expected`).
fn item_of(item: &CellItem, index: usize) -> Result<Option<Item>, ToolError> {
    if item.address.trim_matches(py_space).is_empty() {
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            "each cell needs an address, as Stock!D10",
            WayOut::one(Value::from("Stock!D10")),
        )
        .at(format!("cells[{index}].address")));
    }
    let mut given: Vec<&str> = Vec::new();
    for (name, set) in [
        ("text", item.text.is_some()),
        ("number", item.number.is_some()),
        ("bool", item.bool.is_some()),
        ("date", item.date.is_some()),
        ("formula", item.formula.is_some()),
        ("blank", item.blank == Some(true)),
        ("markdown", item.markdown.is_some()),
    ] {
        if set {
            given.push(name);
        }
    }
    if given.is_empty()
        && item.comment.is_some()
        && item.format.is_none()
        && item.expect.is_none()
        && item.expect_value.is_none()
    {
        // the cell's note alone
        return Ok(None);
    }
    let [name] = given.as_slice() else {
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            format!(
                "give exactly one of {} ({} given)",
                VALUE_FIELDS.join(", "),
                given.len()
            ),
            WayOut::names(VALUE_FIELDS).unwrap_or_else(|| WayOut::one(Value::from("text"))),
        )
        .at(format!("cells[{index}]")));
    };
    if item.format.is_some() && *name != "date" {
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            "format is a date's format: give it with date",
            WayOut::one(Value::from("date")),
        )
        .at(format!("cells[{index}].format")));
    }
    let given = match *name {
        "blank" => Given::Blank,
        "text" => Given::Text(item.text.clone().unwrap_or_default()),
        "bool" => Given::Bool(item.bool.unwrap_or(false)),
        "formula" => Given::Formula(item.formula.clone().unwrap_or_default()),
        "number" => item.number.as_ref().map_or(Given::Number(0.0), number_of),
        "date" => Given::Date(item.date.clone().unwrap_or_default(), item.format.clone()),
        _ => Given::Markdown(item.markdown.clone().unwrap_or_default()),
    };
    let expect = (item.expect.is_some() || item.expect_value.is_some()).then(|| Expect {
        kind: item.expect.map(|e| match e {
            SetCellsExpect::Empty | SetCellsExpect::Blank => "blank",
            SetCellsExpect::Text => "text",
            SetCellsExpect::Number => "number",
            SetCellsExpect::Bool => "bool",
            SetCellsExpect::Error => "error",
            SetCellsExpect::Formula => "formula",
        }),
        shown: item.expect_value.clone(),
    });
    Ok(Some(Item {
        address: item.address.clone(),
        given,
        expect,
    }))
}

/// Every item's `row` within `i64`: the walk takes a whole number past it, which no item
/// reads (an internal error, as the arguments' read gave it before `cells` was typed: a
/// refusal is a follow-up).
fn rows_in_range(args: &XlsxSetCells) -> Result<(), ToolError> {
    let past = args
        .cells
        .iter()
        .position(|item| item.row.as_ref().is_some_and(|row| row.as_i64().is_none()));
    match past {
        None => Ok(()),
        Some(index) => Err(ToolError::internal(
            format!("the validated argument cells[{index}].row is not a whole number"),
            "xlsx_set_cells:arguments",
        )),
    }
}

/// The rows the items allocate (`row`, 0.1's `_allocated`): each a value by a new key's
/// row address with its sheet row, once.
fn allocated(args: &XlsxSetCells) -> Result<Vec<Allocate>, ToolError> {
    let mut out: Vec<Allocate> = Vec::new();
    for (index, item) in args.cells.iter().enumerate() {
        let Some(row) = item.row.as_ref().and_then(Number::as_i64) else {
            continue;
        };
        let found = value_by_key(&item.address)
            .ok()
            .and_then(|(address, key, _)| row_address(&address, &key).map(|a| (a, key)));
        let Some((address, key)) = found else {
            // A way out where 0.1 gave none (`keyed-way-out-row-2026-12-06`).
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                "row goes with a value by a new key, t:<table>/<key>/<column>",
                WayOut::one(Value::from("t:<table>/<key>/<column>")),
            )
            .at(format!("cells[{index}].row")));
        };
        if !out.iter().any(|a| a.row == row && a.address == address) {
            out.push(Allocate { address, key, row });
        }
    }
    Ok(out)
}

/// Refuse a cell of a column the application withholds from the model (0.1's
/// `_withheld`): an address that does not read is left to the plan.
fn withheld(call: &BookCall<'_>, items: &[Item], notes: &[NoteItem]) -> Result<(), ToolError> {
    let mut refused: Vec<String> = Vec::new();
    let addresses = items.iter().map(|i| &i.address).chain(notes.iter().map(|n| &n.address));
    for address in addresses {
        let Some((sheet, cell)) = cell_of(call.book, call.regions, address) else {
            continue;
        };
        if call.regions.withheld(&sheet.name).iter().any(|a| a.contains(cell)) && !refused.contains(address) {
            refused.push(address.clone());
        }
    }
    if refused.is_empty() {
        return Ok(());
    }
    let listed: Vec<Value> = refused.iter().take(20).map(|a| Value::from(a.as_str())).collect();
    Err(ToolError::refusal(
        Refusal::Refused,
        format!(
            "{} cell(s) are in columns withheld from you: they are not written here",
            refused.len()
        ),
        WayOut::one(Value::from("describe")),
    )
    .at("cells")
    .with_detail("code", Value::from("withheld"))
    .with_detail("addresses", Value::Array(listed)))
}

/// The sheet and cell an address names, where it reads as a cell of a sheet shown.
fn cell_of<'w>(
    book: &'w ooxml_sheets::Workbook,
    regions: &ooxml_sheets::source::Regions,
    address: &str,
) -> Option<(&'w SheetEntry, Cell)> {
    let Ok(Address::Range(range)) = parse_address(address) else {
        return None;
    };
    if range.kind() != Kind::Cell {
        return None;
    }
    let cell = range.cell()?;
    let sheet = regions.sheet_of(book, range.sheet()).ok()?;
    Some((sheet, cell))
}

/// The call's writes, worked out on the head.
struct SetCells<'a> {
    items: Vec<Item>,
    /// The cells' notes (`comment`), written after the values in the same step.
    notes: Vec<NoteItem>,
    /// The rows the items allocate to new keys.
    allocate: Vec<Allocate>,
    revision: Option<i64>,
    writes: Writes<'a>,
}

/// How a call's cells are written (0.1's `set_cells` options), whatever names them: the
/// items of `xlsx_set_cells`, or the cells of `xlsx_write_table`'s block.
pub(super) struct Writes<'a> {
    pub(super) replace_formulas: bool,
    /// A date into a cell whose format would not show it is given Excel's format for it,
    /// never refused (0.1's `typed`: `write_table`, `append_rows`).
    pub(super) typed: bool,
    pub(super) doc: &'a str,
    pub(super) limit: usize,
    /// The host's write policies, each narrowing the ones before.
    pub(super) policies: &'a [WritePolicy],
    /// Whether the cells are planned by the facts a block's cells share (a block names each
    /// cell once; a row the sheet lacks holds nothing; a sheet that guards nothing is asked
    /// once), as every tool does; else every cell is asked everything, as a cell named by
    /// itself is: what the planning by block is tested against.
    pub(super) by_block: bool,
}

impl BookEdit for SetCells<'_> {
    fn prepare(&self, head: &Head<'_>) -> Result<Prepared, ToolError> {
        self.check_revision(head)?;
        let writer = Writes::writer(head, head.package.clone())?;
        let prepared = self.writes.prepare(
            head,
            writer,
            |writer, refusals| self.targets(head, writer, refusals),
            None,
            |code, first| self.way_out(code, first),
        )?;
        if self.notes.is_empty() {
            return Ok(prepared);
        }
        let guards = Guards::new(head, self.writes.policies, self.writes.doc)?;
        let mut refusals = Refusals::default();
        let limit = self.writes.limit.max(1);
        let prepared = notes::write_notes(head, &guards, &self.notes, limit, prepared, &mut refusals)?;
        match refusals.error(|code, first| self.way_out(code, first)) {
            Some(error) => Err(error),
            None => Ok(prepared),
        }
    }
}

impl Writes<'_> {
    /// The writer of an edit on `head`, over `package` (the head's, or one made from it),
    /// opening the sheets on the layouts carried to the head, and the shared strings on the
    /// index carried to it where that is still the index of `package`'s table.
    pub(super) fn writer(head: &Head<'_>, package: ooxml_opc::Package) -> Result<WorkbookWriter, ToolError> {
        Ok(WorkbookWriter::for_edit_carrying(package, head.sources.take_strings())
            .map_err(sheets_error)?
            .with_layouts(head.sources.layouts()))
    }

    /// The cells `targets` names, checked against `head` and written by `writer` in one step:
    /// the reply's data (0.1's `Written.as_dict`), the package and the facts carried to it;
    /// every refusal met before anything changes, with `way_out` (a strict workbook first).
    /// `after`: the table the call makes or grows.
    pub(super) fn prepare<'t>(
        &self,
        head: &Head<'_>,
        mut writer: WorkbookWriter,
        targets: impl FnOnce(&mut WorkbookWriter, &mut Refusals) -> Result<Vec<Target<'t>>, ToolError>,
        after: Option<After<'_>>,
        way_out: impl FnOnce(&str, &str) -> WayOut,
    ) -> Result<Prepared, ToolError> {
        if head.book.strict() {
            // 0.1's plan refuses a strict workbook before it reads a cell
            return Err(edit_error(
                "strict",
                None,
                &[],
                &[],
                0,
                &[],
                read_again(self.doc, "describe"),
            ));
        }
        let mut refusals = Refusals::default();
        let targets = targets(&mut writer, &mut refusals)?;
        let (found, names) = tables_for(head, &targets)?;
        let tables = Tables::of(&found, head.regions).named(&names);
        let tables = after.into_iter().fold(tables, Tables::with);
        let planned = self.plan(head, &mut writer, (targets, &tables), &mut refusals)?;
        if let Some(error) = refusals.error(way_out) {
            return Err(error);
        }
        let (changed, released, fixed) = write_all(&mut writer, &planned, head.book.date1904())?;
        // a table grown by rows appended changes the workbook whatever its cells
        let finished = if changed > 0 || writer.tables_changed() {
            writer.finish_written().map_err(sheets_error)?
        } else {
            None
        };
        let (package, carried) = match finished.filter(|(p, _)| !p.same_parts(head.package)) {
            Some((package, writes)) => {
                let carried = head.sources.carried(writes, &package);
                (Some(package), Some(carried))
            }
            None => (None, None),
        };
        let (invalid, unchecked, why) = validated(head, &planned)?;
        let calculation = calculation(head, changed);
        let listed = |wanted: &dyn Fn(&Planned) -> bool| -> Vec<usize> {
            planned
                .iter()
                .enumerate()
                .filter(|(_, w)| wanted(w))
                .map(|(n, _)| n)
                .collect()
        };
        let escaped = listed(&|w| escapes(&w.value));
        let (one, another) = less_shown(&planned);
        let unknown = listed(&|w| matches!(&w.value, Given::Formula(text) if tables.unmeasured(text)));
        let short_date = listed(&|w| w.format == Some(NumberFormatRef::Id(SHORT_DATE)));
        let time_format = listed(&Planned::timed);
        let mut out = self.reply(
            &planned,
            changed,
            &released,
            &fixed,
            &[
                ("invalid", invalid.as_slice()),
                ("unchecked", unchecked.as_slice()),
                ("escaped", escaped.as_slice()),
                ("short_date", short_date.as_slice()),
                ("time_format", time_format.as_slice()),
                ("one_of_many", one.as_slice()),
                ("other_value", another.as_slice()),
                ("unknown_function", unknown.as_slice()),
            ],
            calculation,
        );
        if let Some(out) = out.as_object_mut() {
            list_said(out, &why);
        }
        let mut reads = parts_of(&planned);
        reads.insert(head.book.part().to_owned());
        Ok(Prepared {
            out,
            package,
            reads: reads.into_iter().collect(),
            carried,
        })
    }
}

/// What a reply says of the workbook's formulas' cached values after `changed` cells changed:
/// `invalidated` (Excel recalculates on open), else `cached_unverified`.
pub(super) fn calculation(head: &Head<'_>, changed: usize) -> &'static str {
    let calc = head.book.calculation();
    if changed > 0 || calc.full_calc_on_load || calc.manual {
        "invalidated"
    } else {
        "cached_unverified"
    }
}

/// The parts of the sheets written: each once (a block's cells share theirs), not a copy a cell.
fn parts_of(planned: &[Planned]) -> BTreeSet<String> {
    let mut parts: Vec<&Arc<str>> = Vec::new();
    for write in planned {
        if !parts.last().is_some_and(|p| Arc::ptr_eq(p, &write.part)) {
            parts.push(&write.part);
        }
    }
    parts.into_iter().map(|p| p.to_string()).collect()
}

/// The formulas typed that show one value of many, and those that show another value ([`shows`]),
/// each by its place in `planned`.
fn less_shown(planned: &[Planned]) -> (Vec<usize>, Vec<usize>) {
    let found = planned.iter().enumerate().filter_map(|(n, write)| match &write.value {
        Given::Formula(text) if text.contains(['(', ':', '[', '{']) => shows(text).map(|less| (n, less)),
        _ => None,
    });
    let (one, another): (Vec<_>, Vec<_>) = found.partition(|(_, less)| *less == Shows::One);
    let places = |of: Vec<(usize, Shows)>| of.into_iter().map(|(n, _)| n).collect();
    (places(one), places(another))
}

/// A warning for each kind of formula in a reply that shows less in Excel than the same text typed
/// there would ([`shows`]), or may show `#NAME?`.
pub(super) fn shows_less(data: &Value) -> impl Iterator<Item = String> + '_ {
    let count = |name: &str| {
        let shown = data.get(name)?.as_array()?.len();
        let cut = data.get(format!("{name}_cut")).and_then(Value::as_u64).unwrap_or(0);
        Some(shown as u64 + cut)
    };
    let said = [
        (
            "one_of_many",
            "formula cell(s) have a result that can be of many cells (one_of_many): in this file Excel shows one value \
             of it in that cell and nothing beside it. Write one formula for each cell, as INDEX(SORT(A2:A9),1), \
             INDEX(SORT(A2:A9),2), or one that gives a single value",
        ),
        (
            "other_value",
            "formula cell(s) calculate with whole ranges inside a function (other_value): in this file Excel takes one \
             cell of each range there, so the value is wrong or an error. Write SUMPRODUCT(A2:A9*B2:B9) for a sum of \
             products, a function with conditions (SUMIFS, MAXIFS, AVERAGEIFS), or a helper column",
        ),
        (
            "unknown_function",
            "formula cell(s) call a function that is neither one of Excel's as we measured them nor a name of this \
             workbook (unknown_function): Excel may show #NAME? there. Check its spelling, or use another function",
        ),
    ];
    said.into_iter()
        .filter_map(move |(name, text)| count(name).map(|n| format!("{n} {text}")))
}

/// The planned writes made (shared formula groups whose master is written handed on first, a
/// date's format and a line break's wrapping given); how many changed a cell, the masters
/// released, and the cells of lines in a row of a fixed height (each by its place in
/// `planned`). The cells of one row, in the order planned, go to the writer as a row
/// ([`WorkbookWriter::write_row`], made whole where the sheet has no such row); a write that
/// releases a shared formula ends the row before it and goes by itself.
fn write_all(
    writer: &mut WorkbookWriter,
    planned: &[Planned],
    date1904: bool,
) -> Result<(usize, Vec<usize>, Vec<usize>), ToolError> {
    write_planned(writer, planned, date1904, true)
}

/// [`write_all`], the rows given to the writer whole where `by_rows`, else every cell by
/// itself (what the tests compare them with).
fn write_planned(
    writer: &mut WorkbookWriter,
    planned: &[Planned],
    date1904: bool,
    by_rows: bool,
) -> Result<(usize, Vec<usize>, Vec<usize>), ToolError> {
    let mut changed = 0usize;
    let mut released = Vec::new();
    let mut fixed = Vec::new();
    let mut written_by_sheet: BTreeMap<&str, Vec<Cell>> = BTreeMap::new();
    for write in planned {
        written_by_sheet.entry(&*write.sheet).or_default().push(write.cell);
    }
    let mut row = RowRun::default();
    for (n, write) in planned.iter().enumerate() {
        if write.release {
            changed += row.flush(writer)?;
            let cells = written_by_sheet.get(&*write.sheet).cloned().unwrap_or_default();
            let moved = writer
                .release_shared(&write.sheet, write.cell, &translate, &cells)
                .map_err(sheets_error)?;
            if !moved.is_empty() {
                released.push(n);
            }
        }
        let style = formatted(writer, write)?;
        let value = stored(&write.value, date1904);
        if by_rows && !write.release {
            if !row.takes(write) {
                changed += row.flush(writer)?;
                row.sheet = Some(Arc::clone(&write.sheet));
                row.row = write.cell.row;
            }
            row.cells.push((write.cell.column, value, style));
            continue;
        }
        changed += row.flush(writer)?;
        if writer
            .write(&write.sheet, write.cell, &value, style)
            .map_err(sheets_error)?
        {
            changed += 1;
        }
    }
    changed += row.flush(writer)?;
    for (n, write) in planned.iter().enumerate().filter(|(_, w)| w.wrap) {
        if writer
            .custom_height(&write.sheet, write.cell.row)
            .map_err(sheets_error)?
        {
            fixed.push(n);
        }
    }
    if changed > 0 {
        // No table's columns are named again: 0.1 refuses a write to a header cell
        // (`table_header`, a block over a table `table_overlap`), and a name already apart
        // from its header is left as the file has it.
        writer.invalidate_calculation();
    }
    Ok((changed, released, fixed))
}

/// The cells of one row of one sheet planned one after the other, not yet written: a
/// cell's format is worked out before the cells planned ahead of it in its row are written,
/// which gives the same format (a cell's own, its row's or its column's, none of which a
/// write of another cell changes).
#[derive(Default)]
struct RowRun {
    sheet: Option<Arc<str>>,
    row: u32,
    cells: Vec<RowCell>,
}

impl RowRun {
    /// Whether `write` goes on this run: the same sheet and row.
    fn takes(&self, write: &Planned) -> bool {
        self.sheet.as_ref().is_some_and(|s| Arc::ptr_eq(s, &write.sheet)) && self.row == write.cell.row
    }

    /// The run written as a row, emptied; how many cells changed.
    fn flush(&mut self, writer: &mut WorkbookWriter) -> Result<usize, ToolError> {
        let Some(sheet) = self.sheet.take() else {
            return Ok(0);
        };
        // (the run's cells cleared, not taken: the next row reuses their room)
        let written = writer.write_row(&sheet, self.row, &self.cells).map_err(sheets_error);
        self.cells.clear();
        written
    }
}

/// The format `write` gives its cell: a date's number format, then the wrapping a line break
/// needs, each on the cell's format as a value typed there takes it (0.1's `set_cells`).
fn formatted(writer: &mut WorkbookWriter, write: &Planned) -> Result<Option<u32>, ToolError> {
    let mut style = write.style;
    if let Some(format) = &write.format {
        let base = writer.style(&write.sheet, write.cell, true).map_err(sheets_error)?;
        style = Some(writer.with_number_format(base, format).map_err(sheets_error)?);
    }
    if write.wrap {
        if let Some(count) = writer.style_count().map_err(sheets_error)? {
            let base = match style {
                Some(style) => style,
                None => writer.style(&write.sheet, write.cell, true).map_err(sheets_error)?,
            };
            if (base as usize) < count {
                style = Some(writer.with_wrap_text(base).map_err(sheets_error)?);
            }
        }
    }
    Ok(style)
}

impl SetCells<'_> {
    /// The call's `revision`, where given, met by the head; else 0.1's `revision` refusal.
    fn check_revision(&self, head: &Head<'_>) -> Result<(), ToolError> {
        if let Some(revision) = self.revision {
            if u64::try_from(revision).ok() != Some(head.version) {
                return Err(edit_error(
                    "revision",
                    Some(format!(
                        "the call was made for version {revision}; the workbook is at version {}: read what \
                         changed, then write again",
                        head.version
                    )),
                    &[],
                    &[],
                    0,
                    &[],
                    read_again(self.writes.doc, "describe"),
                ));
            }
        }
        Ok(())
    }
}

impl Writes<'_> {
    /// Every write checked (0.1's `plan` and `_Check.one`), refusals noted: the cells
    /// `targets` names (by `xlsx_set_cells`: values by key found, new rows given out), each
    /// in the call's order, a new row's key cell before its other cells. Every address is read
    /// before, as 0.1's plan reads them before it checks a cell.
    fn plan(
        &self,
        head: &Head<'_>,
        writer: &mut WorkbookWriter,
        (targets, tables): (Vec<Target<'_>>, &Tables<'_>),
        refusals: &mut Refusals,
    ) -> Result<Vec<Planned>, ToolError> {
        let by_block = self.by_block;
        let mut out = Vec::new();
        let mut seen = Seen::default();
        let mut facts: Vec<Facts> = Vec::new();
        let mut masters: Vec<(usize, ooxml_sheets::write::SharedGroup)> = Vec::new();
        let mut guarded = Guards::new(head, self.policies, self.doc)?;
        let mut formats = DateFormats::default();
        let mut reads = Reads::new(by_block);
        let (named, rows_of) = named_and_rows(&targets, by_block);
        seen.cells.0.reserve(named);
        for entry in targets {
            let Target {
                sheet, cell, new_row, ..
            } = entry;
            let Some(index) = seen.sheet(sheet, cell, refusals) else {
                continue;
            };
            let Some(seen_sheet) = seen.sheets.get(index) else {
                continue;
            };
            let place = Place::new(&seen_sheet.shown, cell);
            // a block names each of its cells once
            if !(by_block && entry.block) && !seen.cells.first((index, cell, new_row), &place, refusals) {
                continue;
            }
            if facts.len() == index {
                facts.push(Facts::of(head, (writer, &rows_of), (sheet, seen_sheet), &guarded)?);
            }
            let Some(fact) = facts.get(index) else { continue };
            let (part, name) = (&seen_sheet.part, &seen_sheet.name);
            if !(by_block && fact.open)
                && !guarded.allows(
                    writer,
                    (sheet, part, fact.protected),
                    (cell, new_row != NewRowCell::No),
                    &|| place.label(),
                    refusals,
                )?
            {
                continue;
            }
            let at = (&**name, index, cell);
            let content = reads.content(writer, at)?;
            let given = value_of(&entry.given, &place, refusals);
            let Some((value, wrap)) = given.and_then(|given| as_stored(given, &entry, tables, &place, refusals)) else {
                continue;
            };
            let Some((value, style, format)) =
                self.dated(head, (writer, &mut reads), at, value, &place, &mut formats, refusals)?
            else {
                continue;
            };
            if !expected((head, sheet), &content, (entry.expect, &place), refusals)? {
                continue;
            }
            let formula = matches!(value, Given::Formula(_) | Given::ColumnFormula(_));
            if !guarded.formulas(formula, content.formula.is_some(), &|| place.label(), refusals) {
                continue;
            }
            let mut write = Planned {
                shown: Arc::clone(&seen_sheet.shown),
                sheet: Arc::clone(name),
                part: Arc::clone(part),
                cell,
                value,
                old: content.held(),
                style,
                format,
                wrap,
                release: false,
                new_row: new_row == NewRowCell::Key,
            };
            inherit((writer, &mut reads), index, &mut write)?;
            if !guards(fact, &content, &mut write, refusals, self.replace_formulas) {
                continue;
            }
            released(writer, &mut write, out.len(), &mut masters)?;
            out.push(write);
        }
        shifted_masters(&out, masters, refusals);
        Ok(out)
    }
}

/// What the plan reads of the cells it writes, through the writer: a cell's content and its
/// format. Planned by block ([`Writes::by_block`]), whether the sheet holds a cell's row is
/// asked once a row: a row it lacks holds nothing, its cells no format of their own, and a
/// value typed there takes its column's, read once a sheet and column. The writer writes
/// nothing while the plan reads.
struct Reads {
    by_block: bool,
    /// The last row asked of: its sheet's place in the plan, its number, and whether the
    /// sheet lacks it.
    row: Option<(usize, u32, bool)>,
    /// The format of each column of each sheet asked of, as a value typed in a row the
    /// sheet lacks takes it.
    columns: HashMap<(usize, u32), u32>,
}

/// A cell the plan reads: its sheet's name as stored, the sheet's place in the plan, the cell.
type At<'a> = (&'a str, usize, Cell);

impl Reads {
    fn new(by_block: bool) -> Reads {
        Reads {
            by_block,
            row: None,
            columns: HashMap::new(),
        }
    }

    /// Whether the sheet lacks the cell's row (by a block's planning; else never said).
    fn lacks(&mut self, writer: &mut WorkbookWriter, (name, index, cell): At<'_>) -> Result<bool, ToolError> {
        if !self.by_block {
            return Ok(false);
        }
        if let Some((at, row, lacked)) = self.row {
            if at == index && row == cell.row {
                return Ok(lacked);
            }
        }
        let lacked = !writer.has_row(name, cell.row).map_err(sheets_error)?;
        self.row = Some((index, cell.row, lacked));
        Ok(lacked)
    }

    /// What the cell holds now ([`WorkbookWriter::content`]).
    fn content(&mut self, writer: &mut WorkbookWriter, at: At<'_>) -> Result<CellContent, ToolError> {
        if self.lacks(writer, at)? {
            return Ok(CellContent {
                kind: "blank",
                ..CellContent::default()
            });
        }
        writer.content(at.0, at.2).map_err(sheets_error)
    }

    /// The cell's format ([`WorkbookWriter::style`]).
    fn style(&mut self, writer: &mut WorkbookWriter, at: At<'_>, inherited: bool) -> Result<u32, ToolError> {
        if !self.lacks(writer, at)? {
            return writer.style(at.0, at.2, inherited).map_err(sheets_error);
        }
        if !inherited {
            return Ok(0);
        }
        let (name, index, cell) = at;
        match self.columns.entry((index, cell.column)) {
            Entry::Occupied(found) => Ok(*found.get()),
            Entry::Vacant(slot) => Ok(*slot.insert(writer.style(name, cell, true).map_err(sheets_error)?)),
        }
    }
}

impl SetCells<'_> {
    /// The cells the call names, in its order (0.1's `plan` before `_Check.one`): by address,
    /// by key, and the cells of the new rows the call allocates, each new row's key cell
    /// first; the refusals of what names none noted.
    fn targets<'h>(
        &'h self,
        head: &Head<'h>,
        writer: &mut WorkbookWriter,
        refusals: &mut Refusals,
    ) -> Result<Vec<Target<'h>>, ToolError> {
        let mut keys = Keys::new(head);
        let explicit = keys.allocations(&self.allocate, refusals)?;
        let allocated: HashSet<TableKey> = explicit.iter().map(Allocation::table_key).collect();
        let mut found = Vec::new();
        let mut pending: Vec<(usize, NewCell, &Item)> = Vec::new();
        for (order, item) in self.items.iter().enumerate() {
            if is_keyed(&item.address) {
                let shown = format!("cells[{order}]");
                match keys.resolve((&item.address, &shown), &allocated, refusals)? {
                    Some(Resolved::Found(cell)) => found.push(Target::of(order, (cell.sheet, cell.cell), item)),
                    Some(Resolved::New(new)) => pending.push((order, new, item)),
                    None => {}
                }
            } else if let Some((sheet, cell)) = target(head, &item.address, refusals) {
                found.push(Target::of(order, (sheet, cell), item));
            }
        }
        if pending.is_empty() && explicit.is_empty() {
            return Ok(found);
        }
        let (rows, refused) = keys.assign(writer, &explicit)?;
        for allocation in &explicit {
            if let Some((code, detail)) = refused.get(&allocation.table_key()) {
                refusals.add(code, &allocation.shown, Some(detail.clone()));
            }
        }
        let mut keyed: HashSet<TableKey> = HashSet::new();
        // a new key is always one the call allocates: refused once, as the allocation
        for (order, new, item) in pending {
            let key = (new.table.clone(), new.key.clone());
            let Some(row) = rows.get(&key) else { continue };
            if keyed.insert(key) {
                found.push(Target::key(order, row, &new.key));
            }
            let column = row.columns.get(new.column).copied().unwrap_or(row.key_column);
            found.push(Target {
                new_row: NewRowCell::Row,
                ..Target::of(order, (row.sheet, Cell { row: row.row, column }), item)
            });
        }
        for (n, allocation) in explicit.iter().enumerate() {
            let key = allocation.table_key();
            if let Some(row) = rows.get(&key) {
                if keyed.insert(key) {
                    found.push(Target::key(self.items.len() + n, row, &allocation.key));
                }
            }
        }
        found.sort_by_key(|t| (t.order, t.sub));
        Ok(found)
    }
}

/// A cell the call names, before its checks: its place in the call (a new row's key cell
/// before the row's other cells), its sheet and cell, the value and expectation, and
/// whether it is a new row's.
pub(super) struct Target<'h> {
    order: usize,
    sub: u8,
    sheet: &'h SheetEntry,
    cell: Cell,
    given: Cow<'h, Given>,
    expect: Option<&'h Expect>,
    new_row: NewRowCell,
    /// A block's cell (`xlsx_write_table`'s, an append's): no other cell of the call is it.
    block: bool,
}

/// Whether a cell is a new row's: its key cell, another of its cells, or neither.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NewRowCell {
    No,
    Key,
    Row,
}

impl<'h> Target<'h> {
    fn of(order: usize, (sheet, cell): (&'h SheetEntry, Cell), item: &'h Item) -> Target<'h> {
        Target {
            order,
            sub: 1,
            sheet,
            cell,
            given: Cow::Borrowed(&item.given),
            expect: item.expect.as_ref(),
            new_row: NewRowCell::No,
            block: false,
        }
    }

    /// A cell of a block, `given` its value (`xlsx_write_table`).
    pub(super) fn block(order: usize, sheet: &'h SheetEntry, cell: Cell, given: &'h Given) -> Target<'h> {
        Target {
            order,
            sub: 1,
            sheet,
            cell,
            given: Cow::Borrowed(given),
            expect: None,
            new_row: NewRowCell::No,
            block: true,
        }
    }

    /// A new row's key cell, written with its key (a number where 0.1 writes one).
    fn key(order: usize, row: &NewRow<'h>, key: &str) -> Target<'h> {
        Target {
            order,
            sub: 0,
            sheet: row.sheet,
            cell: Cell {
                row: row.row,
                column: row.key_column,
            },
            given: Cow::Owned(row.number.map_or_else(|| Given::Text(key.to_owned()), Given::Number)),
            expect: None,
            new_row: NewRowCell::Key,
            block: false,
        }
    }
}

/// The sheets a call named so far, each by its place in the plan, and its cells named.
#[derive(Default)]
struct Seen<'h> {
    cells: Named,
    sheets: Vec<SheetSeen>,
    /// The last sheet named and its place: a block's cells name one sheet.
    last: Option<(&'h SheetEntry, usize)>,
}

/// A sheet a call named: its part, its name as stored and as an address gives it.
struct SheetSeen {
    part: Arc<str>,
    name: Arc<str>,
    shown: Arc<str>,
}

/// The cells a call named so far, by their sheet's place, and whether each was a new
/// row's key cell.
#[derive(Default)]
struct Named(HashMap<(usize, u32, u32), bool>);

impl<'h> Seen<'h> {
    /// The place of `sheet` in the plan, where it is a worksheet; `None`, refused (`cell`
    /// named), otherwise.
    fn sheet(&mut self, sheet: &'h SheetEntry, cell: Cell, refusals: &mut Refusals) -> Option<usize> {
        if let Some((last, index)) = self.last {
            if std::ptr::eq(last, sheet) {
                return Some(index);
            }
        }
        let (Some(part), true) = (
            sheet.part.as_deref(),
            sheet.kind.as_deref().unwrap_or("worksheet") == "worksheet",
        ) else {
            refusals.add("not_a_worksheet", &Labels::default().of(sheet, cell), None);
            return None;
        };
        let index = match self.sheets.iter().position(|s| &*s.part == part) {
            Some(index) => index,
            None => {
                let shown = quote_sheet(&sheet.name).unwrap_or_else(|_| sheet.name.clone());
                self.sheets.push(SheetSeen {
                    part: Arc::from(part),
                    name: Arc::from(sheet.stored_name()),
                    shown: Arc::from(shown),
                });
                self.sheets.len() - 1
            }
        };
        self.last = Some((sheet, index));
        Some(index)
    }
}

impl Named {
    /// Whether `cell` of the sheet at `index` is not named before in the call; refused
    /// otherwise.
    fn first(
        &mut self,
        (index, cell, new_row): (usize, Cell, NewRowCell),
        place: &Place<'_>,
        refusals: &mut Refusals,
    ) -> bool {
        let at = (index, cell.row, cell.column);
        if let Some(&key_cell) = self.0.get(&at) {
            let detail = key_cell.then(|| "a new row's key cell is written from its address".to_owned());
            refusals.add("duplicate_cell", &place.label(), detail);
            return false;
        }
        self.0.insert(at, new_row == NewRowCell::Key);
        true
    }
}

/// A cell's address as a reply names it: `Stock!D10`, its sheet's name quoted once a sheet
/// rather than once a cell (a block's cells are on one sheet).
#[derive(Default)]
struct Labels {
    /// The last sheet's name and its name as an address gives it.
    sheet: Option<(String, String)>,
}

impl Labels {
    fn of(&mut self, sheet: &SheetEntry, cell: Cell) -> String {
        if self.sheet.as_ref().is_none_or(|(name, _)| *name != sheet.name) {
            let quoted = quote_sheet(&sheet.name).unwrap_or_else(|_| sheet.name.clone());
            self.sheet = Some((sheet.name.clone(), quoted));
        }
        let quoted = self
            .sheet
            .as_ref()
            .map_or(sheet.name.as_str(), |(_, quoted)| quoted.as_str());
        format_cell(quoted, cell.row, cell.column)
    }
}

/// A new cell given its row's or column's format, as one typed there takes it, where the
/// write gives it none (its sheet at `index` in the plan).
fn inherit(
    (writer, reads): (&mut WorkbookWriter, &mut Reads),
    index: usize,
    write: &mut Planned,
) -> Result<(), ToolError> {
    if write.style.is_none() && write.format.is_none() && !matches!(write.value, Given::Blank) {
        let at = (&*write.sheet, index, write.cell);
        let inherited = reads.style(writer, at, true)?;
        if inherited != reads.style(writer, at, false)? {
            write.style = Some(inherited);
        }
    }
    Ok(())
}

/// The sheet and cell `address` names; `None`, its refusal noted, where it names none.
fn target<'h>(head: &Head<'h>, address: &str, refusals: &mut Refusals) -> Option<(&'h SheetEntry, Cell)> {
    let shown: String = address.trim_matches(py_space).chars().take(80).collect();
    let parsed = parse_address(address);
    let Ok(Address::Range(range)) = parsed else {
        if parsed.is_err() {
            refusals.add("bad_address", &shown, None);
        } else {
            refusals.add("bad_address", &shown, Some(CELL_FORMS.into()));
        }
        return None;
    };
    let Some(cell) = range.cell().filter(|_| range.kind() == Kind::Cell) else {
        refusals.add("bad_address", &shown, Some(CELL_FORMS.into()));
        return None;
    };
    let Ok(sheet) = head.regions.sheet_of(head.book, range.sheet()) else {
        refusals.add("bad_address", &shown, Some("no such sheet".into()));
        return None;
    };
    Some((sheet, cell))
}

/// Each written master of a shared formula group whose formula cannot be moved to the
/// group's other cells refused (`shared_formula`).
fn shifted_masters(out: &[Planned], masters: Vec<(usize, ooxml_sheets::write::SharedGroup)>, refusals: &mut Refusals) {
    for (at, group) in masters {
        let Some(write) = out.get(at) else { continue };
        let written: BTreeSet<Cell> = out.iter().filter(|w| w.part == write.part).map(|w| w.cell).collect();
        let moved = group
            .members
            .iter()
            .filter(|m| !written.contains(m))
            .try_for_each(|member| {
                shift(
                    &group.text,
                    i64::from(member.row) - i64::from(write.cell.row),
                    i64::from(member.column) - i64::from(write.cell.column),
                )
                .map(drop)
            });
        if moved.is_err() {
            refusals.add("shared_formula", &write.label(), Some(SHIFT_REFUSED.into()));
        }
    }
}

impl SetCells<'_> {
    /// A refusal's way out: the same call writing over formulas, or the read of the first
    /// cell refused.
    fn way_out(&self, code: &str, first: &str) -> WayOut {
        if code == "formula_cell" {
            let mut arguments = Map::new();
            arguments.insert("doc".into(), Value::from(self.writes.doc));
            arguments.insert("replace_formulas".into(), Value::Bool(true));
            arguments.insert("cells".into(), Value::Array(Vec::new()));
            return WayOut::call(ooxml_tools::TryCall {
                tool: "xlsx_set_cells".into(),
                arguments,
                fill: vec!["cells".into()],
            });
        }
        if first.starts_with("cells[") || first.starts_with("allocate[") {
            // an item by key whose table was not found: what the workbook has
            return read_again(self.writes.doc, "describe");
        }
        read_again(self.writes.doc, first)
    }
}

impl Writes<'_> {
    /// The reply (0.1's `Written.as_dict`).
    /// `released`, `fixed` and each of `lists` name the cells by their place in `planned`.
    fn reply(
        &self,
        planned: &[Planned],
        changed: usize,
        released: &[usize],
        fixed: &[usize],
        lists: &[(&str, &[usize])],
        calculation: &str,
    ) -> Value {
        let limit = self.limit.max(1);
        let mut out = Map::new();
        out.insert("written".into(), Value::from(planned.len()));
        out.insert("changed".into(), Value::from(changed));
        let cells: Vec<Value> = planned
            .iter()
            .take(limit)
            .map(|w| {
                let mut one = Map::new();
                one.insert("a".into(), Value::from(w.label()));
                one.insert("old".into(), Value::from(w.old));
                Value::Object(one)
            })
            .collect();
        out.insert("cells".into(), Value::Array(cells));
        if planned.len() > limit {
            out.insert("cells_cut".into(), Value::from(planned.len() - limit));
        }
        if !released.is_empty() {
            out.insert("released".into(), labels(planned, released, limit));
        }
        if !fixed.is_empty() {
            out.insert("fixed_height".into(), labels(planned, fixed, limit));
        }
        let mut new_rows: Vec<String> = Vec::new();
        for write in planned.iter().filter(|w| w.new_row) {
            let label = write.label();
            if !new_rows.contains(&label) {
                new_rows.push(label);
            }
        }
        if !new_rows.is_empty() {
            out.insert("new_rows".into(), listed(&new_rows, limit));
        }
        for &(name, found) in lists {
            if !found.is_empty() {
                out.insert(name.into(), labels(planned, found, limit));
                if found.len() > limit {
                    out.insert(format!("{name}_cut"), Value::from(found.len() - limit));
                }
            }
        }
        out.insert("calculation".into(), Value::from(calculation));
        Value::Object(out)
    }
}

/// Why a shared formula's master is refused: its text cannot be moved to a member.
const SHIFT_REFUSED: &str = "a reference the lexer cannot move";

/// What 0.1's refusal of a cell address says the forms are.
const CELL_FORMS: &str = "a cell with its sheet, as Stock!D10, or a value by key, as t:stock/<key>/<column>";

fn listed(items: &[String], limit: usize) -> Value {
    Value::from(items.iter().take(limit).cloned().collect::<Vec<_>>())
}

/// The labels of the cells at `found` in `planned`, at most `limit` (the only ones made).
fn labels(planned: &[Planned], found: &[usize], limit: usize) -> Value {
    Value::from(
        found
            .iter()
            .take(limit)
            .filter_map(|&n| planned.get(n).map(Planned::label))
            .collect::<Vec<_>>(),
    )
}

/// What the guards ask of one sheet, read once per call (0.1's `_SheetFacts`).
struct Facts {
    merges: Vec<Area>,
    arrays: Arc<[Area]>,
    headers: Vec<(u32, u32, u32, u32)>,
    protected: bool,
    /// Whether the call's [`Guards`] let every cell of the sheet be written: it is not
    /// protected, and holds no free capacity row and no policy narrows the call.
    open: bool,
}

impl Facts {
    /// The facts of `sheet` (`seen` in the call): its rows opened for the writer and its
    /// facts read from its skeleton and that pass where they are not kept
    /// ([`WorkbookWriter::write_facts`]);
    /// then the call's rows of it (`rows_of`, by sheet) read ahead together (round 69).
    fn of(
        head: &Head<'_>,
        (writer, rows_of): (&mut WorkbookWriter, &HashMap<&str, Vec<u32>>),
        (sheet, seen): (&SheetEntry, &SheetSeen),
        guarded: &Guards,
    ) -> Result<Facts, ToolError> {
        let (name, part) = (&*seen.name, &*seen.part);
        let found = writer
            .write_facts(name, head.sources, head.book, sheet, head.settings)
            .map_err(|e| ToolError::internal(e.message, WHERE))?;
        let rows = rows_of.get(sheet.name.as_str()).map_or(&[][..], Vec::as_slice);
        writer.read_ahead(name, rows).map_err(sheets_error)?;
        let tables = head.book.tables().map_err(sheets_error)?;
        let headers = tables
            .iter()
            .filter(|t| t.sheet == sheet.name && t.header_rows > 0)
            .filter_map(|t| {
                let area = t.area?;
                let rows = u32::try_from(t.header_rows).ok()?;
                Some((
                    area.first.row,
                    area.first.row + rows - 1,
                    area.first.column,
                    area.last.column,
                ))
            })
            .collect();
        Ok(Facts {
            merges: found.merges,
            arrays: found.arrays,
            headers,
            protected: found.protected,
            open: !found.protected && guarded.guards_nothing(part),
        })
    }
}

/// How many cells the call's targets name one by one (a block's aside, planned by block),
/// and the rows they all name, by sheet (read ahead together: round 69).
fn named_and_rows<'t>(targets: &[Target<'t>], by_block: bool) -> (usize, HashMap<&'t str, Vec<u32>>) {
    let named = targets.iter().filter(|t| !(by_block && t.block)).count();
    let mut rows: HashMap<&str, Vec<u32>> = HashMap::new();
    for target in targets {
        rows.entry(target.sheet.name.as_str())
            .or_default()
            .push(target.cell.row);
    }
    (named, rows)
}

/// A number as JSON gave it: a whole number past 2^53, which a double does not hold exactly,
/// apart (0.1 compares the whole number itself, before it is a double).
pub(super) fn number_of(given: &Number) -> Given {
    const EXACT: u64 = 1 << 53;
    let whole = given
        .as_u64()
        .or_else(|| given.as_i64().map(i64::unsigned_abs))
        .map(|n| n > EXACT);
    match whole {
        Some(true) => Given::Inexact,
        _ => Given::Number(given.as_f64().unwrap_or(0.0)),
    }
}

/// The value to write, checked (0.1's `_value`), and whether its text needs wrapping; `None`,
/// the refusal noted, when refused. A date is read in the plan, against its cell.
fn value_of(given: &Given, place: &Place<'_>, refusals: &mut Refusals) -> Option<(Given, bool)> {
    if let Given::Markdown(text) = given {
        return markdown(text, place, refusals);
    }
    let checked = match given {
        Given::Inexact => {
            refusals.add(
                "bad_number",
                &place.label(),
                Some("a whole number past 2^53 is not held exactly: write it as text".into()),
            );
            None
        }
        Given::Unheld(kind) => {
            refusals.add(
                "bad_value",
                &place.label(),
                Some(format!("not a value a cell holds: {kind}")),
            );
            None
        }
        Given::ColumnFormula(text) => Some(Given::Formula(text.clone())),
        Given::Formula(text) => match formula_problem(text) {
            Some(problem) => {
                refusals.add("bad_formula", &place.label(), Some(problem));
                None
            }
            None => Some(given.clone()),
        },
        Given::Text(text) => {
            let length = text.chars().count();
            if length > MAX_TEXT {
                refusals.add(
                    "text_too_long",
                    &place.label(),
                    Some(format!("{} characters", thousands(length))),
                );
                return None;
            }
            if needs_xstring(text) {
                let stored = encode_xstring(text).chars().count();
                if stored > MAX_TEXT {
                    refusals.add(
                        "text_too_long",
                        &place.label(),
                        Some(format!(
                            "{} characters as stored, its characters XML cannot carry written _xHHHH_ as Excel \
                             writes them",
                            thousands(stored)
                        )),
                    );
                    return None;
                }
            }
            if text.is_empty() {
                refusals.add(
                    "bad_value",
                    &place.label(),
                    Some("empty text is no value: write None for a blank".into()),
                );
                return None;
            }
            Some(given.clone())
        }
        _ => Some(given.clone()),
    };
    checked.map(|g| (g, false))
}

/// `{"markdown": text}` as the value written (0.1's `_markdown`): rich text, or plain text when
/// nothing in it is bold, italic or struck through; wrapped where it has a line break.
fn markdown(text: &str, place: &Place<'_>, refusals: &mut Refusals) -> Option<(Given, bool)> {
    let length = text.chars().count();
    if length > MAX_TEXT * 4 {
        refusals.add(
            "text_too_long",
            &place.label(),
            Some(format!("{} characters of Markdown", thousands(length))),
        );
        return None;
    }
    let runs = cell_runs(text);
    let shown = plain(&runs);
    if shown.is_empty() {
        refusals.add(
            "bad_value",
            &place.label(),
            Some("the Markdown holds no text: write None for a blank".into()),
        );
        return None;
    }
    let length = shown.chars().count();
    if length > MAX_TEXT {
        refusals.add(
            "text_too_long",
            &place.label(),
            Some(format!("{} characters", thousands(length))),
        );
        return None;
    }
    let wrap = shown.contains('\n');
    if runs.iter().any(Run::formatted) {
        Some((Given::Rich(runs), wrap))
    } else {
        Some((Given::Text(shown), wrap))
    }
}

/// A value with the style a kept format gives a new cell and the number format to give it.
type DatedValue = (Given, Option<u32>, Option<NumberFormatRef>);

impl Writes<'_> {
    /// A date read and its cell's format worked out (0.1's `_moment` and `_dated`): the value,
    /// the style a kept format gives a new cell, and the number format to give the cell;
    /// anything else as it was. `None`, the refusal noted, when refused. With `typed`, a cell
    /// whose format would not show it is given Excel's format for a typed value instead.
    #[allow(clippy::too_many_arguments)]
    fn dated(
        &self,
        head: &Head<'_>,
        (writer, reads): (&mut WorkbookWriter, &mut Reads),
        at: At<'_>,
        value: Given,
        place: &Place<'_>,
        formats: &mut DateFormats,
        refusals: &mut Refusals,
    ) -> Result<Option<DatedValue>, ToolError> {
        let Given::Date(text, format) = value else {
            return Ok(Some((value, None, None)));
        };
        let date1904 = head.book.date1904();
        let moment = match dated::moment(&text, &head.settings.locale.date_order) {
            Ok(moment) => moment,
            Err(detail) => {
                refusals.add("bad_date", &place.label(), Some(detail));
                return Ok(None);
            }
        };
        if let Some(detail) = dated::before_first(moment, date1904) {
            refusals.add("bad_date", &place.label(), Some(detail));
            return Ok(None);
        }
        let count = writer.style_count().map_err(sheets_error)?;
        if let Some(code) = format {
            let problem = dated::format_problem(&code, moment.kind()).or_else(|| {
                count
                    .is_none()
                    .then(|| "the workbook has no cell formats to give it one: write the date as text".into())
            });
            if let Some(problem) = problem {
                refusals.add("date_format", &place.label(), Some(problem));
                return Ok(None);
            }
            return Ok(Some((Given::Moment(moment), None, Some(NumberFormatRef::Code(code)))));
        }
        let style = reads.style(writer, at, true)?;
        let own = reads.style(writer, at, false)?;
        let found = formats.of(head, style)?;
        Ok(match dated::shows(moment, style, count, found) {
            Ok(Dated::Format(format)) => Some((Given::Moment(moment), None, Some(format))),
            Ok(Dated::Keep) => Some((Given::Moment(moment), (style != own).then_some(style), None)),
            Err(_) if self.typed && count.is_some() => {
                Some((Given::Moment(moment), None, Some(NumberFormatRef::Id(moment.builtin()))))
            }
            Err(detail) => {
                refusals.add("date_format", &place.label(), Some(detail));
                None
            }
        })
    }
}

/// A write that releases a shared formula, `at` in the plan: its group noted where the cell
/// is the group's master; else it has none to release.
fn released(
    writer: &mut WorkbookWriter,
    write: &mut Planned,
    at: usize,
    masters: &mut Vec<(usize, ooxml_sheets::write::SharedGroup)>,
) -> Result<(), ToolError> {
    if !write.release {
        return Ok(());
    }
    match writer.shared_group(&write.sheet, write.cell).map_err(sheets_error)? {
        Some(group) if group.master == write.cell => masters.push((at, group)),
        _ => write.release = false,
    }
    Ok(())
}

/// The number formats one call's dates are checked against: the workbook's styles read
/// once, and each cell format's number format classified once (the head's, which the call
/// does not change).
#[derive(Default)]
struct DateFormats {
    styles: Option<Styles>,
    formats: HashMap<u32, NumberFormat>,
}

impl DateFormats {
    /// The number format of the cell format `style`, as read in the locale's language.
    fn of(&mut self, head: &Head<'_>, style: u32) -> Result<&NumberFormat, ToolError> {
        let Self { styles, formats } = self;
        match formats.entry(style) {
            Entry::Occupied(found) => Ok(found.into_mut()),
            Entry::Vacant(slot) => {
                let styles = match styles {
                    Some(styles) => styles,
                    None => styles.insert(
                        head.book
                            .styles(BuiltinFormats::for_locale(&head.settings.locale))
                            .map_err(sheets_error)?,
                    ),
                };
                Ok(slot.insert(styles.format(i64::from(style))))
            }
        }
    }
}

/// Why a formula's text cannot be written (0.1's `_formula_problem`).
fn formula_problem(text: &str) -> Option<String> {
    let body = text.strip_prefix('=').unwrap_or(text);
    if body.trim_matches(py_space).is_empty() {
        return Some("a formula needs text; write None for a blank".into());
    }
    if body.chars().count() > MAX_TEXT {
        return Some("longer than a cell holds".into());
    }
    let found = match tokens(body) {
        Ok(found) => found,
        Err(error) => return Some(error.message().into()),
    };
    let mut depth = 0i64;
    for token in found.iter().filter(|t| t.kind == TokenKind::Other) {
        depth += count(&token.text, '(') - count(&token.text, ')');
        if depth < 0 {
            break;
        }
    }
    (depth != 0).then(|| "its parentheses do not pair".into())
}

/// Whether `value` is stored with characters escaped that XML cannot carry.
fn escapes(value: &Given) -> bool {
    match value {
        Given::Text(t) | Given::Formula(t) | Given::ColumnFormula(t) => needs_xstring(t),
        Given::Rich(runs) => runs.iter().any(|r| needs_xstring(&r.text)),
        _ => false,
    }
}

/// A workbook's Excel tables, and the names it defines.
type Defined = (Arc<[Table]>, Arc<[DefinedName]>);

/// The workbook's Excel tables, and its names, where a formula of `targets` may need them.
fn tables_for(head: &Head<'_>, targets: &[Target<'_>]) -> Result<Defined, ToolError> {
    let any = |needs: fn(&str) -> bool| {
        let one = |t: &Target<'_>| matches!(&*t.given, Given::Formula(text) if needs(text));
        targets.iter().any(one)
    };
    let tables = any(|text| text.contains('[')).then(|| head.book.tables());
    let names = any(|text| text.contains('(')).then(|| head.book.defined_names());
    Ok((
        tables.transpose().map_err(sheets_error)?.unwrap_or_default(),
        names.transpose().map_err(sheets_error)?.unwrap_or_default(),
    ))
}

/// `given` with a typed formula's structured references and names as a file holds them; `None`, the refusal
/// noted, where they cannot be. The file's own, a table's calculated column, stays as it is.
fn as_stored(
    given: (Given, bool),
    target: &Target<'_>,
    tables: &Tables<'_>,
    place: &Place<'_>,
    refusals: &mut Refusals,
) -> Option<(Given, bool)> {
    let text = match &*target.given {
        Given::Formula(text) if text.contains(['[', '(', '@', '#']) => text,
        _ => return Some(given),
    };
    let problem = match tables.stored(text, (&target.sheet.name, target.cell)) {
        Ok(None) => return Some(given),
        Ok(Some(text)) => match formula_problem(&text) {
            None => return Some((Given::Formula(text), given.1)),
            Some(problem) => problem,
        },
        Err(problem) => problem,
    };
    refusals.add("bad_formula", &place.label(), Some(problem));
    None
}

fn count(text: &str, c: char) -> i64 {
    i64::try_from(text.matches(c).count()).unwrap_or(i64::MAX)
}

/// Whether the write passes the guards (0.1's `_guards`); the refusal noted otherwise.
fn guards(facts: &Facts, content: &CellContent, write: &mut Planned, refusals: &mut Refusals, replace: bool) -> bool {
    let cell = write.cell;
    if matches!(content.formula_type.as_deref(), Some("array" | "dataTable"))
        || facts.arrays.iter().any(|a| a.contains(cell))
    {
        refusals.add("array_formula", &write.label(), None);
        return false;
    }
    if let Some(area) = facts.merges.iter().find(|a| a.contains(cell) && cell != a.first) {
        let first = area.first.reference().unwrap_or_default();
        let whole = area.reference().unwrap_or_default();
        let sheet = &write.shown;
        refusals.add(
            "merged_cell",
            &write.label(),
            Some(format!(
                "write {first}, the first cell of the merged area {whole}; or split the area first: xlsx_format \
                 target {sheet}!{whole} merge false"
            )),
        );
        return false;
    }
    if facts.headers.iter().any(|(top, bottom, left, right)| {
        (*top..=*bottom).contains(&cell.row) && (*left..=*right).contains(&cell.column)
    }) {
        refusals.add("table_header", &write.label(), None);
        return false;
    }
    if content.formula.is_some() {
        if !replace {
            refusals.add("formula_cell", &write.label(), None);
            return false;
        }
        if content.formula_type.as_deref() == Some("shared")
            && content.formula.as_deref().is_some_and(|f| !f.is_empty())
        {
            write.release = true;
        }
    }
    true
}

/// Whether the cell at `place` of `sheet`, holding `content`, holds what was expected, where
/// anything was (a formula, the value a read gives it); refused, the refusal and what the cell
/// holds noted, otherwise.
///
/// # Errors
/// As [`calculated`].
fn expected(
    (head, sheet): (&Head<'_>, &SheetEntry),
    content: &CellContent,
    (expect, place): (Option<&Expect>, &Place<'_>),
    refusals: &mut Refusals,
) -> Result<bool, ToolError> {
    let Some(expect) = expect else { return Ok(true) };
    let given = match (&content.formula, &expect.shown) {
        (Some(_), Some(_)) => calculated(head, (sheet, place.cell), content)?,
        _ => None,
    };
    if meets(given.as_ref().unwrap_or(content), expect, head.book.date1904()) {
        return Ok(true);
    }
    let held = content.held();
    let label = place.label();
    refusals.add("not_expected", &label, Some(format!("it holds {}", article(held))));
    refusals.hold(&label, held);
    Ok(false)
}

/// Whether `content` holds what was expected (0.1's `_meets` with `_Shown`).
fn meets(content: &CellContent, expect: &Expect, date1904: bool) -> bool {
    if expect.kind.is_some_and(|k| k != content.held()) {
        return false;
    }
    let Some(shown) = &expect.shown else { return true };
    let held = content.value.as_ref();
    match (content.kind, held) {
        ("text", Some(Held::Text(t))) => decode_xstring(t) == *shown,
        ("error", Some(Held::Text(t))) => t == shown,
        ("bool", Some(Held::Bool(b))) => {
            shown.trim_matches(py_space).to_lowercase() == if *b { "true" } else { "false" }
        }
        ("number", Some(Held::Number(n) | Held::Integer(n))) => {
            if iso_serial(shown, date1904).is_some_and(|s| s == *n) {
                return true;
            }
            shown
                .trim_matches(py_space)
                .parse::<f64>()
                .is_ok_and(|v| v.is_finite() && v == *n)
        }
        _ => false,
    }
}

/// The formula cell `cell` of `sheet` as a read gives it, where it gives another value than the
/// one saved: `content` with its calculated value, or none where an edit outdated the saved one.
///
/// # Errors
/// The call was cancelled, or the sheet cannot be read.
fn calculated(
    head: &Head<'_>,
    (sheet, cell): (&SheetEntry, Cell),
    content: &CellContent,
) -> Result<Option<CellContent>, ToolError> {
    let area = Area {
        first: cell,
        last: cell,
    };
    let read = read_area(head.book, sheet, area, head.settings).map_err(sheets_error)?;
    let mut found = read.filled().into_iter().flatten().filter(Serving::wants);
    let Some(mut found) = found.next() else { return Ok(None) };
    let unserved = head.tables().serving().serve([&mut found]);
    unserved.map_err(|e| source_error(e.into()))?;
    if Serving::wants(&found) {
        return Ok(None);
    }
    let (kind, value) = match (found.serial, found.v) {
        (Some(serial), _) => ("number", Some(Held::Number(serial))),
        (_, CellData::Integer(n)) => ("number", n.to_string().parse().ok().map(Held::Number)),
        (_, CellData::Float(n)) => ("number", Some(Held::Number(n))),
        (_, CellData::Bool(b)) => ("bool", Some(Held::Bool(b))),
        (_, CellData::Text(text)) if found.t == ValueType::Error => ("error", Some(Held::Text(text))),
        (_, CellData::Text(text)) => ("text", Some(Held::Text(text))),
        (_, CellData::Blank) => ("blank", None),
    };
    Ok(Some(CellContent {
        kind,
        value,
        ..content.clone()
    }))
}

/// The serial of `YYYY-MM-DD` in the workbook's date system.
fn iso_serial(text: &str, date1904: bool) -> Option<f64> {
    let text = text.trim_matches(py_space);
    let b = text.as_bytes();
    if b.len() != 10 || b.get(4) != Some(&b'-') || b.get(7) != Some(&b'-') {
        return None;
    }
    let part = |r: std::ops::Range<usize>| {
        text.get(r)
            .filter(|p| p.bytes().all(|c| c.is_ascii_digit()))?
            .parse()
            .ok()
    };
    let (y, m, d): (i64, i64, i64) = (part(0..4)?, part(5..7)?, part(8..10)?);
    if !is_real_day(y, m, d) {
        return None;
    }
    #[allow(clippy::cast_precision_loss)]
    day_serial(y, m, d, date1904).map(|s| s as f64)
}

fn article(kind: &str) -> String {
    match kind {
        "blank" => "nothing".into(),
        "error" => "an error".into(),
        "formula" => "a formula".into(),
        "bool" => "a boolean".into(),
        other => format!("a {other}"),
    }
}

/// The value as the writer is given it (0.1's `stored`: text, rich text's runs and a formula's
/// text as ST_Xstrings; a date as its serial in the workbook's date system).
fn stored(value: &Given, date1904: bool) -> CellWrite {
    match value {
        Given::Blank | Given::Inexact | Given::Date(..) | Given::Markdown(_) | Given::Unheld(_) => CellWrite::Blank,
        Given::Moment(moment) => moment.serial(date1904).map_or(CellWrite::Blank, CellWrite::Number),
        Given::Rich(runs) => CellWrite::Rich(rich_stored(runs)),
        Given::Text(text) => CellWrite::Text(encode_xstring(text)),
        Given::Number(n) => CellWrite::Number(*n),
        Given::Bool(b) => CellWrite::Bool(*b),
        Given::Formula(text) | Given::ColumnFormula(text) => CellWrite::Formula {
            text: encode_xstring(text),
            cached: None,
        },
    }
}

/// A shared formula's text moved by a member's offset.
fn translate(text: &str, rows: i64, columns: i64) -> Result<String, SheetsError> {
    shift(text, rows, columns).map_err(|_| SheetsError::InvalidWrite(SHIFT_REFUSED.into()))
}

/// The cells written whose data validation does not allow the value, and those whose rule
/// cannot be checked without evaluating it or whose list has values not calculated, each by its
/// place in `planned` (0.1's `_checked`; advisory: a rule that cannot be read leaves every cell
/// unchecked), and why those lists' values are not. Each sheet's rules, and their lists, are read
/// once; the cells of a sheet with none are passed over.
fn validated(head: &Head<'_>, planned: &[Planned]) -> Result<(Vec<usize>, Vec<usize>, Uncalculated), ToolError> {
    let mut rules: Vec<(&Arc<str>, Vec<_>)> = Vec::new();
    // the sheet of the cell before, and its place in `rules`: a block's cells share theirs
    let mut last: Option<(&Arc<str>, usize)> = None;
    let (mut invalid, mut unchecked) = (Vec::new(), Vec::new());
    // why the lists' values are not calculated, and the lists it says it of
    let (mut why, mut lists) = (Uncalculated::default(), Vec::new());
    let mut memo = Bounds::new();
    for (n, write) in planned.iter().enumerate() {
        let at = match last {
            Some((part, at)) if Arc::ptr_eq(part, &write.part) => at,
            _ => {
                let at = match rules.iter().position(|(part, _)| part.as_ref() == write.part.as_ref()) {
                    Some(at) => at,
                    None => {
                        let Some(found) = sheet_rules(head, &write.part)? else {
                            return Ok((Vec::new(), (0..planned.len()).collect(), Uncalculated::default()));
                        };
                        rules.push((&write.part, found));
                        rules.len() - 1
                    }
                };
                last = Some((&write.part, at));
                at
            }
        };
        let Some(rules) = rules.get(at).map(|(_, r)| r).filter(|r| !r.is_empty()) else {
            continue;
        };
        let rich;
        let iso;
        let value = match &write.value {
            Given::Blank | Given::Inexact | Given::Date(..) | Given::Markdown(_) | Given::Unheld(_) => Checked::Blank,
            Given::Formula(_) | Given::ColumnFormula(_) => Checked::Formula,
            Given::Text(t) => Checked::Text(t),
            Given::Rich(runs) => {
                rich = plain(runs);
                Checked::Text(&rich)
            }
            Given::Moment(moment) => {
                iso = moment.iso();
                Checked::Date {
                    serial: moment.serial(head.book.date1904()).unwrap_or(0.0),
                    iso: &iso,
                }
            }
            Given::Number(n) => Checked::Number(*n),
            Given::Bool(b) => Checked::Bool(*b),
        };
        match check(
            head.book,
            head.regions,
            head.settings,
            rules,
            write.cell,
            &value,
            &mut memo,
        ) {
            Some(Found::Invalid) => invalid.push(n),
            Some(Found::Unchecked) => unchecked.push(n),
            Some(Found::NotCalculated(list)) => {
                unchecked.push(n);
                if !lists.contains(&std::ptr::from_ref(list)) {
                    lists.push(std::ptr::from_ref(list));
                    why.add(list);
                }
            }
            None => {}
        }
    }
    Ok((invalid, unchecked, why))
}

/// The rules of the sheet `part`; `None` where they cannot be read.
fn sheet_rules(head: &Head<'_>, part: &str) -> Result<Option<Vec<ValidationRule>>, ToolError> {
    let Some(sheet) = head.book.sheets().iter().find(|s| s.part.as_deref() == Some(part)) else {
        return Ok(Some(Vec::new()));
    };
    match head.tables().validations(sheet) {
        Ok(found) => Ok(Some(found)),
        Err(stopped) if stopped.kind == SourceErrorKind::Stopped => Err(source_error(stopped)),
        Err(_) => Ok(None),
    }
}

/// Rich text's runs as ST_Xstrings (0.1's `stored` of `RichText`): where an escape-like text
/// spans two runs (`_x00` | `41_`), the underscore a run ends with escaped.
fn rich_stored(runs: &[Run]) -> Vec<RichRun> {
    let one = |run: &Run, text: String| RichRun {
        text,
        bold: run.bold,
        italic: run.italic,
        strike: run.strike,
    };
    let text = plain(runs);
    if !runs.iter().any(|r| needs_xstring(&r.text)) && !needs_xstring(&text) {
        return runs.iter().map(|r| one(r, r.text.clone())).collect();
    }
    let mut out: Vec<RichRun> = runs.iter().map(|r| one(r, encode_xstring(&r.text))).collect();
    let joined: String = out.iter().map(|r| r.text.as_str()).collect();
    if decode_xstring(&joined) != text {
        let last = out.len().saturating_sub(1);
        for run in out.iter_mut().take(last) {
            run.text = partial_escaped(&run.text);
        }
    }
    out
}

/// `text` with the underscore of an escape-like end (`_x`, `_x0`, ... `_x0041`) written
/// `_x005F_` (0.1's `_PARTIAL`).
fn partial_escaped(text: &str) -> String {
    let at = text.rfind("_x").filter(|at| {
        let tail = &text[at + 2..];
        tail.len() <= 4 && tail.bytes().all(|b| b.is_ascii_hexdigit())
    });
    match at {
        Some(at) => format!("{}_x005F_{}", &text[..at], &text[at + 1..]),
        None => text.to_owned(),
    }
}

/// A library error as 0.1 answered it ([`write_error`]).
fn sheets_error(error: SheetsError) -> ToolError {
    write_error(error, WHERE)
}

mod notes;
#[cfg(test)]
mod tests;

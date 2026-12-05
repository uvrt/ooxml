//! Owns: `xlsx_set_cells` as xlsx-agent 0.1.43 serves it (`tools/edit.py` and
//! `edit/cells.py`): each item's one value checked, every cell planned against its sheet's
//! guards (a formula, an array formula or data table, a merged area's other cells, a table's
//! header, a cell named twice, a column withheld from the model) and the call's
//! expectations and `revision`, every refusal before anything changes; then the cells
//! written in one step, a shared formula's master handed to its next member, every
//! formula's cached value invalidated (`fullCalcOnLoad`, the calculation chain dropped),
//! and the reply: the cells with their old types, counts, data validations not met.
//!
//! Waiting for E5-1b and E5-1c: dates and Markdown, values by row key, the host's write
//! policy and protected sheets (each refused as not supported yet, nothing changed).
//!
//! Must not: name a value, a text or a formula in a reply or a refusal.

use super::checked::{check, Bounds, Checked, Found};
use super::{edit_error, read_again, BookEdit, Head, Prepared, Refusals};
use crate::args::{SetCellsCells, SetCellsExpect, XlsxSetCells};
use crate::call::{refusal, BookCall};
use ooxml_opc::Package;
use ooxml_sheets::address::{format_cell, parse_address, quote_sheet, Address, Kind};
use ooxml_sheets::book::{decode_xstring, encode_xstring, needs_xstring, SheetEntry};
use ooxml_sheets::cells::{day_serial, is_real_day};
use ooxml_sheets::formula::{shift, tokens, TokenKind};
use ooxml_sheets::write::{CellContent, CellWrite, MAX_TEXT};
use ooxml_sheets::{Area, Cell, SheetsError, Value as Held, WorkbookWriter};
use ooxml_tools::{Done, Failure, Refusal, ToolError, ToolResult, WayOut};
use ooxml_xml::view::py_space;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// The most cells one call writes.
pub const MAX_CELLS: usize = 5_000;
/// The value fields of a cell, exactly one of which an item gives.
const VALUE_FIELDS: [&str; 7] = ["text", "number", "bool", "date", "formula", "blank", "markdown"];
/// A whole number beyond this is not held exactly by a double.
const MAX_EXACT: f64 = 9_007_199_254_740_992.0;
/// Where this module's internal errors say they came from.
const WHERE: &str = "tools-sheets:set_cells";

/// One item's value, as the call gives it.
#[derive(Debug, Clone, PartialEq)]
enum Given {
    Blank,
    Text(String),
    Number(f64),
    /// A whole number past 2^53, as JSON gave it.
    Inexact,
    Bool(bool),
    Formula(String),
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
    label: String,
    sheet: String,
    part: String,
    cell: Cell,
    value: Given,
    old: &'static str,
    style: Option<u32>,
    release: bool,
}

/// `xlsx_set_cells`'s handler.
pub fn xlsx_set_cells(args: &XlsxSetCells, call: &BookCall<'_>) -> ToolResult<Value> {
    match run(args, call) {
        Ok(result) => result,
        Err(error) => ToolResult::failed(error),
    }
}

fn run(args: &XlsxSetCells, call: &BookCall<'_>) -> Result<ToolResult<Value>, ToolError> {
    if args.cells.len() > MAX_CELLS {
        return Err(ToolError::failure(
            Failure::Limit,
            format!(
                "{} cells; at most {} a call: send the rest in another",
                thousands(args.cells.len()),
                thousands(MAX_CELLS)
            ),
        )
        .at("cells"));
    }
    if !call.policies.is_empty() || !call.regions.declared().is_empty() {
        // the host's write policy and declared tables' capacity rows: E5-1c
        return Err(refusal(
            "xlsx_set_cells under declared tables or a write policy on a workbook",
        ));
    }
    let raw = call.arguments.get("cells").and_then(Value::as_array);
    let mut items = Vec::with_capacity(args.cells.len());
    for (index, item) in args.cells.iter().enumerate() {
        items.push(item_of(item, index, raw.and_then(|r| r.get(index)))?);
    }
    withheld(call, &items)?;
    let Some(editor) = call.editor else {
        return Err(ToolError::internal("no editor for a workbook edit", WHERE));
    };
    let edit = SetCells {
        items,
        replace_formulas: args.replace_formulas.unwrap_or(false),
        revision: args.revision,
        doc: call.doc,
        limit: call.limits.list_items,
    };
    let edited = editor.run(&edit)?;
    let data = edited.out;
    let written = data.get("written").and_then(Value::as_u64).unwrap_or(0);
    let changed = data.get("changed").and_then(Value::as_u64).unwrap_or(0);
    let mut summary = format!("Wrote {written} cell(s) ({changed} changed)");
    if changed > 0 {
        summary.push_str("; formula caches invalidated");
    }
    let mut done = Done::new(summary);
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
    if edited.changed {
        done.changed.push(call.doc.to_owned());
    }
    done.data = Some(data);
    Ok(ToolResult::done(done))
}

/// `n` with thousands separators (Python's `{n:,}`).
fn thousands(n: usize) -> String {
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
fn item_of(item: &SetCellsCells, index: usize, raw: Option<&Value>) -> Result<Item, ToolError> {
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
    if item.row.is_some() || item.address.trim_start().starts_with("t:") {
        return Err(refusal("xlsx_set_cells by row key on a workbook"));
    }
    let given = match *name {
        "blank" => Given::Blank,
        "text" => Given::Text(item.text.clone().unwrap_or_default()),
        "bool" => Given::Bool(item.bool.unwrap_or(false)),
        "formula" => Given::Formula(item.formula.clone().unwrap_or_default()),
        "number" => {
            let number = item.number.unwrap_or(0.0);
            let whole = raw
                .and_then(|r| r.get("number"))
                .is_some_and(|n| n.is_i64() || n.is_u64());
            if whole && number.abs() > MAX_EXACT {
                Given::Inexact
            } else {
                Given::Number(number)
            }
        }
        "date" => return Err(refusal("xlsx_set_cells date on a workbook")),
        _ => return Err(refusal("xlsx_set_cells markdown on a workbook")),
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
    Ok(Item {
        address: item.address.clone(),
        given,
        expect,
    })
}

/// Refuse a cell of a column the application withholds from the model (0.1's
/// `_withheld`): an address that does not read is left to the plan.
fn withheld(call: &BookCall<'_>, items: &[Item]) -> Result<(), ToolError> {
    let mut refused = Vec::new();
    for item in items {
        let Some((sheet, cell)) = cell_of(call.book, call.regions, &item.address) else {
            continue;
        };
        if call.regions.withheld(&sheet.name).iter().any(|a| a.contains(cell)) {
            refused.push(item.address.clone());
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
    replace_formulas: bool,
    revision: Option<i64>,
    doc: &'a str,
    limit: usize,
}

impl BookEdit for SetCells<'_> {
    fn prepare(&self, head: &Head<'_>) -> Result<Prepared, ToolError> {
        self.check_revision(head)?;
        let mut writer = WorkbookWriter::for_edit(head.package.clone()).map_err(internal)?;
        let mut refusals = Refusals::default();
        let planned = self.plan(head, &mut writer, &mut refusals)?;
        if let Some(error) = refusals.error(|code, first| self.way_out(code, first)) {
            return Err(error);
        }
        let (changed, released) = write_all(&mut writer, &planned)?;
        let package = if changed > 0 {
            writer.finish_package().map_err(internal)?
        } else {
            None
        };
        let (invalid, unchecked) = validated(head, &planned);
        let calculation = if changed > 0 {
            "invalidated"
        } else {
            let calc = head.book.calculation();
            if calc.full_calc_on_load || calc.manual {
                "invalidated"
            } else {
                "cached_unverified"
            }
        };
        let escaped: Vec<String> = planned
            .iter()
            .filter(|w| matches!(&w.value, Given::Text(t) | Given::Formula(t) if needs_xstring(t)))
            .map(|w| w.label.clone())
            .collect();
        let out = self.reply(
            &planned,
            changed,
            &released,
            &invalid,
            &unchecked,
            &escaped,
            calculation,
        );
        let mut reads: BTreeSet<String> = planned.iter().map(|w| w.part.clone()).collect();
        reads.insert(head.book.part().to_owned());
        Ok(Prepared {
            out,
            package: package.filter(|p: &Package| !p.same_parts(head.package)),
            reads: reads.into_iter().collect(),
        })
    }
}

/// The planned writes made (shared formula groups whose master is written handed on first);
/// how many changed a cell, and the masters released.
fn write_all(writer: &mut WorkbookWriter, planned: &[Planned]) -> Result<(usize, Vec<String>), ToolError> {
    let mut changed = 0usize;
    let mut released = Vec::new();
    let mut written_by_sheet: BTreeMap<&str, Vec<Cell>> = BTreeMap::new();
    for write in planned {
        written_by_sheet.entry(&write.sheet).or_default().push(write.cell);
    }
    for write in planned {
        if write.release {
            let cells = written_by_sheet.get(write.sheet.as_str()).cloned().unwrap_or_default();
            let moved = writer
                .release_shared(&write.sheet, write.cell, &translate, &cells)
                .map_err(internal)?;
            if !moved.is_empty() {
                released.push(write.label.clone());
            }
        }
        if writer
            .write(&write.sheet, write.cell, &stored(&write.value), write.style)
            .map_err(internal)?
        {
            changed += 1;
        }
    }
    if changed > 0 {
        writer.invalidate_calculation();
        for sheet in written_by_sheet.keys() {
            writer.sync_tables(sheet).map_err(internal)?;
        }
    }
    Ok((changed, released))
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
                    read_again(self.doc, "describe"),
                ));
            }
        }
        Ok(())
    }
}

impl SetCells<'_> {
    /// Every write checked (0.1's `plan` and `_Check.one`), refusals noted.
    fn plan(
        &self,
        head: &Head<'_>,
        writer: &mut WorkbookWriter,
        refusals: &mut Refusals,
    ) -> Result<Vec<Planned>, ToolError> {
        let mut out = Vec::new();
        let mut seen: BTreeSet<(String, u32, u32)> = BTreeSet::new();
        let mut facts: HashMap<String, Facts> = HashMap::new();
        let mut masters: Vec<(usize, ooxml_sheets::write::SharedGroup)> = Vec::new();
        for item in &self.items {
            let Some((sheet, cell, label)) = target(head, &item.address, refusals) else {
                continue;
            };
            let (Some(part), true) = (
                sheet.part.clone(),
                sheet.kind.as_deref().unwrap_or("worksheet") == "worksheet",
            ) else {
                refusals.add("not_a_worksheet", &label, None);
                continue;
            };
            if !seen.insert((part.clone(), cell.row, cell.column)) {
                refusals.add("duplicate_cell", &label, None);
                continue;
            }
            let name = sheet.stored_name().to_owned();
            if !facts.contains_key(&part) {
                facts.insert(part.clone(), Facts::of(head, sheet)?);
            }
            let Some(fact) = facts.get(&part) else { continue };
            if fact.protected {
                return Err(refusal("xlsx_set_cells on a protected sheet of a workbook"));
            }
            let content = writer.content(&name, cell).map_err(internal)?;
            let Some(value) = value_of(&item.given, &label, refusals) else {
                continue;
            };
            if let Some(expect) = &item.expect {
                if !meets(&content, expect, head.book.date1904()) {
                    let held = content.held();
                    refusals.add("not_expected", &label, Some(format!("it holds {}", article(held))));
                    refusals.hold(&label, held);
                    continue;
                }
            }
            let mut write = Planned {
                label,
                sheet: name,
                part: part.clone(),
                cell,
                value,
                old: content.held(),
                style: None,
                release: false,
            };
            if !matches!(write.value, Given::Blank) {
                // a new cell takes its row's or column's format, as one typed there does
                let inherited = writer.style(&write.sheet, cell, true).map_err(internal)?;
                if inherited != writer.style(&write.sheet, cell, false).map_err(internal)? {
                    write.style = Some(inherited);
                }
            }
            if !guards(fact, &content, &mut write, refusals, self.replace_formulas) {
                continue;
            }
            if write.release {
                if let Some(group) = writer.shared_group(&write.sheet, cell).map_err(internal)? {
                    if group.master == cell {
                        masters.push((out.len(), group));
                    } else {
                        write.release = false;
                    }
                } else {
                    write.release = false;
                }
            }
            out.push(write);
        }
        shifted_masters(&out, masters, refusals);
        Ok(out)
    }
}

/// The sheet, cell and label `address` names; `None`, its refusal noted, where it names none.
fn target<'h>(head: &Head<'h>, address: &str, refusals: &mut Refusals) -> Option<(&'h SheetEntry, Cell, String)> {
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
    let label = format_cell(
        &quote_sheet(&sheet.name).unwrap_or_else(|_| sheet.name.clone()),
        cell.row,
        cell.column,
    );
    Some((sheet, cell, label))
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
            refusals.add("shared_formula", &write.label, Some(SHIFT_REFUSED.into()));
        }
    }
}

impl SetCells<'_> {
    /// A refusal's way out: the same call writing over formulas, or the read of the first
    /// cell refused.
    fn way_out(&self, code: &str, first: &str) -> WayOut {
        if code == "formula_cell" {
            let mut arguments = Map::new();
            arguments.insert("doc".into(), Value::from(self.doc));
            arguments.insert("replace_formulas".into(), Value::Bool(true));
            arguments.insert("cells".into(), Value::Array(Vec::new()));
            return WayOut::call(ooxml_tools::TryCall {
                tool: "xlsx_set_cells".into(),
                arguments,
                fill: vec!["cells".into()],
            });
        }
        read_again(self.doc, first)
    }

    /// The reply (0.1's `Written.as_dict`).
    #[allow(clippy::too_many_arguments)]
    fn reply(
        &self,
        planned: &[Planned],
        changed: usize,
        released: &[String],
        invalid: &[String],
        unchecked: &[String],
        escaped: &[String],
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
                one.insert("a".into(), Value::from(w.label.as_str()));
                one.insert("old".into(), Value::from(w.old));
                Value::Object(one)
            })
            .collect();
        out.insert("cells".into(), Value::Array(cells));
        if planned.len() > limit {
            out.insert("cells_cut".into(), Value::from(planned.len() - limit));
        }
        if !released.is_empty() {
            out.insert("released".into(), listed(released, limit));
        }
        for (name, found) in [("invalid", invalid), ("unchecked", unchecked), ("escaped", escaped)] {
            if !found.is_empty() {
                out.insert(name.into(), listed(found, limit));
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

/// What the guards ask of one sheet, read once per call (0.1's `_SheetFacts`).
struct Facts {
    merges: Vec<Area>,
    arrays: Vec<Area>,
    headers: Vec<(u32, u32, u32, u32)>,
    protected: bool,
}

impl Facts {
    fn of(head: &Head<'_>, sheet: &SheetEntry) -> Result<Facts, ToolError> {
        let found = head
            .sources
            .facts(head.book, sheet, head.settings)
            .map_err(|e| ToolError::internal(e.message, WHERE))?;
        let tables = head.book.tables().map_err(internal)?;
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
            merges: found.merges.clone(),
            arrays: found.arrays.clone(),
            headers,
            protected: found.protected,
        })
    }
}

/// The value to write, checked (0.1's `_value`); `None`, the refusal noted, when refused.
fn value_of(given: &Given, label: &str, refusals: &mut Refusals) -> Option<Given> {
    match given {
        Given::Inexact => {
            refusals.add(
                "bad_number",
                label,
                Some("a whole number past 2^53 is not held exactly: write it as text".into()),
            );
            None
        }
        Given::Formula(text) => match formula_problem(text) {
            Some(problem) => {
                refusals.add("bad_formula", label, Some(problem));
                None
            }
            None => Some(given.clone()),
        },
        Given::Text(text) => {
            let length = text.chars().count();
            if length > MAX_TEXT {
                refusals.add(
                    "text_too_long",
                    label,
                    Some(format!("{} characters", thousands(length))),
                );
                return None;
            }
            if needs_xstring(text) {
                let stored = encode_xstring(text).chars().count();
                if stored > MAX_TEXT {
                    refusals.add(
                        "text_too_long",
                        label,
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
                    label,
                    Some("empty text is no value: write None for a blank".into()),
                );
                return None;
            }
            Some(given.clone())
        }
        _ => Some(given.clone()),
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

fn count(text: &str, c: char) -> i64 {
    i64::try_from(text.matches(c).count()).unwrap_or(i64::MAX)
}

/// Whether the write passes the guards (0.1's `_guards`); the refusal noted otherwise.
fn guards(facts: &Facts, content: &CellContent, write: &mut Planned, refusals: &mut Refusals, replace: bool) -> bool {
    let (cell, label) = (write.cell, write.label.clone());
    if matches!(content.formula_type.as_deref(), Some("array" | "dataTable"))
        || facts.arrays.iter().any(|a| a.contains(cell))
    {
        refusals.add("array_formula", &label, None);
        return false;
    }
    if let Some(area) = facts.merges.iter().find(|a| a.contains(cell) && cell != a.first) {
        let first = ooxml_sheets::address::column_letters(area.first.column).unwrap_or_default();
        refusals.add(
            "merged_cell",
            &label,
            Some(format!("write {first}{}, the merged area's first cell", area.first.row)),
        );
        return false;
    }
    if facts.headers.iter().any(|(top, bottom, left, right)| {
        (*top..=*bottom).contains(&cell.row) && (*left..=*right).contains(&cell.column)
    }) {
        refusals.add("table_header", &label, None);
        return false;
    }
    if content.formula.is_some() {
        if !replace {
            refusals.add("formula_cell", &label, None);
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

/// The value as the writer is given it (0.1's `stored`: text and a formula's text as
/// ST_Xstrings).
fn stored(value: &Given) -> CellWrite {
    match value {
        Given::Blank | Given::Inexact => CellWrite::Blank,
        Given::Text(text) => CellWrite::Text(encode_xstring(text)),
        Given::Number(n) => CellWrite::Number(*n),
        Given::Bool(b) => CellWrite::Bool(*b),
        Given::Formula(text) => CellWrite::Formula {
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
/// cannot be checked without evaluating it (0.1's `_checked`; advisory: a rule that cannot
/// be read leaves every cell unchecked).
fn validated(head: &Head<'_>, planned: &[Planned]) -> (Vec<String>, Vec<String>) {
    let mut rules = HashMap::new();
    let (mut invalid, mut unchecked) = (Vec::new(), Vec::new());
    let mut memo = Bounds::new();
    for write in planned {
        if !rules.contains_key(&write.part) {
            let sheet = head
                .book
                .sheets()
                .iter()
                .find(|s| s.part.as_deref() == Some(&write.part));
            let found = match sheet {
                Some(sheet) => head.regions.validations(head.book, head.sources, head.settings, sheet),
                None => Ok(Vec::new()),
            };
            match found {
                Ok(found) => {
                    rules.insert(write.part.clone(), found);
                }
                Err(_) => return (Vec::new(), planned.iter().map(|w| w.label.clone()).collect()),
            }
        }
        let Some(rules) = rules.get(&write.part).filter(|r| !r.is_empty()) else {
            continue;
        };
        let value = match &write.value {
            Given::Blank | Given::Inexact => Checked::Blank,
            Given::Formula(_) => Checked::Formula,
            Given::Text(t) => Checked::Text(t),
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
            Some(Found::Invalid) => invalid.push(write.label.clone()),
            Some(Found::Unchecked) => unchecked.push(write.label.clone()),
            None => {}
        }
    }
    (invalid, unchecked)
}

fn internal(error: SheetsError) -> ToolError {
    ToolError::internal(error.to_string(), WHERE)
}

#[cfg(test)]
mod tests;

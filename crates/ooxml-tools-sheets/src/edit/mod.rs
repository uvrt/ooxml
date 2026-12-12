//! Owns: a workbook's edits as the tools work them out ([`BookEdit`]: on the head version
//! the session hands it, a new package or nothing), what the session commits them through
//! ([`BookEditor`]), and 0.1's edit refusals ([`Refusals`]: `xlsx_agent.edit.EditError`,
//! every refusal of a call met before anything changes, the first code's cells listed).
//!
//! Must not: commit anything (the session's editor does), or name a value, a text or a
//! formula in a refusal.

mod append;
mod checked;
mod dated;
mod format;
mod guards;
mod keys;
pub(crate) mod manage_sheets;
mod properties;
mod rows_columns;
mod set_cells;
mod write_table;

pub use format::xlsx_format;
pub use manage_sheets::xlsx_manage_sheets;
pub use properties::set_properties;
pub use rows_columns::xlsx_rows_columns;
pub use set_cells::xlsx_set_cells;
pub use write_table::xlsx_write_table;

use crate::refusals::RESAVE;
use ooxml_opc::Package;
use ooxml_sheets::cells::ReadSettings;
use ooxml_sheets::source::{CarriedFacts, Regions, SourceCache};
use ooxml_sheets::{SheetsError, Workbook};
use ooxml_tools::{Refusal, ToolError, TryCall, WayOut};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::sync::Arc;

/// The most cells one refusal's `addresses` lists (0.1's `EditError`).
const MAX_ADDRESSES: usize = 20;
/// The most refusals one error lists (0.1's `MAX_LISTED`).
pub(crate) const MAX_LISTED: usize = 50;

/// The version an edit is worked out on: the head as the session's store holds it.
pub struct Head<'a> {
    /// The workbook read from it.
    pub book: &'a Arc<Workbook>,
    /// Its regions.
    pub regions: &'a Regions,
    /// How its cells are read (the format's reader settings).
    pub settings: &'a ReadSettings,
    /// What reading it keeps.
    pub sources: &'a SourceCache,
    /// Its package, which the edit's changes go from.
    pub package: &'a Package,
    /// Its number (what a call's `revision` names).
    pub version: u64,
}

/// What an edit worked out: its reply's data and, where it changes the workbook, the
/// package it leaves, with the parts its outcome rests on beside the ones it changes.
pub struct Prepared {
    /// The reply's data.
    pub out: Value,
    /// The workbook after it; `None`: nothing changed.
    pub package: Option<Package>,
    /// The parts it read, beside those it changed (a commit meanwhile that changes one
    /// makes the edit worked out again).
    pub reads: Vec<String>,
    /// The facts of the sheets it wrote, carried to its package from the head's (plain cell
    /// writes only, [`SourceCache::carried`]): what the version it makes starts with.
    pub carried: Option<CarriedFacts>,
}

/// One edit, worked out on whatever head the session commits it on.
pub trait BookEdit {
    /// The edit on `head`.
    ///
    /// # Errors
    /// Its refusal, nothing changed.
    fn prepare(&self, head: &Head<'_>) -> Result<Prepared, ToolError>;
}

/// What an edit's commit gave the call.
#[derive(Debug, Clone)]
pub struct Edited {
    /// The reply's data, as the edit worked it out on the head it committed on.
    pub out: Value,
    /// Whether it changed the workbook.
    pub changed: bool,
}

/// Where a call's edits are committed: the session's.
pub trait BookEditor {
    /// `edit`, worked out on the head and committed as one step.
    ///
    /// # Errors
    /// The edit's refusal, or the store's; nothing changed.
    fn run(&self, edit: &dyn BookEdit) -> Result<Edited, ToolError>;
}

/// 0.1's edit refusal codes and what each says (`xlsx_agent.edit.EDIT_CODES`).
fn message_of(code: &str) -> &'static str {
    match code {
        "not_a_worksheet" => "the sheet holds no cells to write",
        "bad_address" => "not a cell address with its sheet, as Stock!D10",
        "duplicate_cell" => "a cell is named twice in one call",
        "bad_value" => "not a value a cell is written with",
        "bad_number" => "not a number a cell holds exactly",
        "text_too_long" => "text longer than a cell holds (32,767 characters); it is never cut",
        "bad_formula" => "not a formula that can be written",
        "bad_date" => "not a date that can be written",
        "date_time" => "a duration or a time zone, which a cell does not hold",
        "date_format" => "the cell's number format does not show the date or time",
        "formula_cell" => "the cell holds a formula: pass replace_formulas to write over it",
        "array_formula" => "the cell is part of an array formula or a data table, written as a whole in Excel",
        "merged_cell" => "the cell is inside a merged area and not its first cell",
        "table_header" => "the cell is a table's header, whose text is its column's name",
        "shared_formula" => {
            "the cell holds a shared formula whose references cannot be moved safely to the group's other cells"
        }
        "protected" => {
            "the sheet is protected: its locked cells, and what its protection does not allow, are not changed"
        }
        "not_writable" => "the host's write policy does not let this cell be written",
        "already_protected" => "the sheet is protected already",
        "password_needed" => "the sheet's protection has a password: give it as password, or unprotect with force",
        "wrong_password" => "the password does not open the sheet's protection: give its password, or force",
        "unchecked_password" => "the sheet's password is hashed in a way not checked here: unprotect it with force",
        "formulas_not_allowed" => "the host's write policy writes no formula here",
        "bad_policy" => "the host's write policy names what the workbook does not have",
        "capacity_row" => "the cell is in a table's free capacity, where a row is started by key",
        "positional" => "a table's row is written by its key, never by its place",
        "no_key_column" => "the table has no key column declared to write by key",
        "missing_key" => "no row has that key",
        "duplicate_key" => "two rows share that key",
        "no_capacity" => "the table has no capacity for new rows",
        "capacity_full" => "the table's capacity for new rows is used up",
        "formula_key" => "the table's key column holds formulas: keys are values the application supplies",
        "not_capacity" => "the row allocated is outside the table's capacity",
        "data_row" => "the row allocated is already one of the table's data rows",
        "not_free" => "the row allocated is not empty",
        "allocated_twice" => "a row or a key is allocated twice",
        "existing_key" => "a row already has the key allocated a new row",
        "capacity_gap" => "the rows allocated leave a blank row below the table's data rows",
        "derived_column" => {
            "the column is read from another column's cells by the table's own rules: write that column"
        }
        "not_expected" => "the cell does not hold what the call expected",
        "not_empty" => "the cell holds a value or a formula, which a block is not written over unless asked",
        "table_overlap" => "a table or an AutoFilter is there, which a block is never written over",
        "bad_table_name" => "not a name Excel gives a table",
        "bad_table_style" => "not a table style the workbook has",
        "totals_referenced" => {
            "something refers to the table's totals row by address, and the row would move down from under it"
        }
        "strict" => "a strict (purl.oclc.org) workbook is not edited until Excel's behaviour on one is measured",
        "no_sheet" => "the workbook has no such sheet",
        "bad_sheet_name" => "not a name Excel gives a sheet",
        "sheet_exists" => "another sheet has that name, as Excel compares names",
        "bad_index" => "not a place among the sheets",
        "bad_state" => "not a sheet's state",
        "structure_locked" => "the workbook's structure is protected",
        "referred" => "something refers to what the change would remove",
        "last_sheet" => "the workbook's last sheet",
        "last_visible" => "the workbook's last visible sheet",
        "revision" => "the workbook is not at the version the call expected",
        "threaded_comment" => "the cell holds a threaded comment, which a note is not written over",
        "not_measured" => "what the workbook holds there is not read here",
        "no_pivot" => "the workbook has no such PivotTable",
        "pivot_part" => "a PivotTable cache is not written as Excel writes one",
        _ => "the edit was refused",
    }
}

/// The refusals one call met, by code, in the order met (0.1's `_Refusals`).
#[derive(Debug, Default)]
pub(crate) struct Refusals {
    found: Vec<(&'static str, String, Option<String>)>,
    /// What each cell an expectation was not met at holds: its type, never its value.
    held: Vec<(String, &'static str)>,
    /// What reads the table an item named by its place in the call (`cells[3]`) is in.
    aims: HashMap<String, String>,
}

impl Refusals {
    pub(crate) fn add(&mut self, code: &'static str, address: &str, detail: Option<String>) {
        self.found.push((code, address.to_owned(), detail));
    }

    /// Whether anything was refused.
    pub(crate) fn any(&self) -> bool {
        !self.found.is_empty()
    }

    /// `shown` (an item named by its place in the call) is in the table `target`.
    pub(crate) fn aim(&mut self, shown: &str, target: &str) {
        self.aims.insert(shown.to_owned(), target.to_owned());
    }

    pub(crate) fn hold(&mut self, address: &str, kind: &'static str) {
        self.held.push((address.to_owned(), kind));
    }

    /// The call's refusal, as 0.1's tool layer gave it (`refused`, its `details`: the
    /// first code's cells, every refusal when there are several, what unexpected cells
    /// hold), with `way_out`; `None` where nothing was refused.
    pub(crate) fn error(&self, way_out: impl FnOnce(&str, &str) -> WayOut) -> Option<ToolError> {
        let (code, first, detail) = self.found.first()?;
        let same: Vec<&str> = self
            .found
            .iter()
            .filter(|(c, _, _)| c == code)
            .map(|(_, a, _)| a.as_str())
            .collect();
        let others = self.found.len() - same.len();
        Some(edit_error(
            code,
            detail.clone(),
            &same,
            &self
                .found
                .iter()
                .take(MAX_LISTED)
                .map(|(c, a, _)| (*c, a.as_str()))
                .collect::<Vec<_>>(),
            others,
            &self.held,
            way_out(code, self.aims.get(first).map_or(first.as_str(), String::as_str)),
        ))
    }
}

/// 0.1's `EditError` as its tool layer made it a `refused` error (`field` `cells`, or
/// `revision` for its code).
pub(crate) fn edit_error(
    code: &str,
    detail: Option<String>,
    addresses: &[&str],
    problems: &[(&str, &str)],
    others: usize,
    held: &[(String, &'static str)],
    way_out: WayOut,
) -> ToolError {
    let mut detail = detail;
    if others > 0 {
        let more = format!("{others} other refusal(s)");
        detail = Some(match detail {
            Some(d) => format!("{d}; {more}"),
            None => more,
        });
    }
    let listed: Vec<&str> = addresses.iter().take(MAX_ADDRESSES).copied().collect();
    let mut message = message_of(code).to_owned();
    if let Some(detail) = detail {
        message = format!("{message}: {detail}");
    }
    if !listed.is_empty() {
        message = format!("{message} ({})", listed.join(", "));
    }
    let mut error = ToolError::refusal(Refusal::Refused, message, way_out)
        .at(if code == "revision" { "revision" } else { "cells" })
        .with_detail("code", Value::from(code))
        .with_detail("addresses", Value::from(listed.clone()));
    if problems.len() > 1 {
        let listed: Vec<Value> = problems
            .iter()
            .map(|(c, a)| {
                let mut one = Map::new();
                one.insert("code".into(), Value::from(*c));
                one.insert("a".into(), Value::from(*a));
                Value::Object(one)
            })
            .collect();
        error = error.with_detail("problems", Value::Array(listed));
    }
    if !held.is_empty() {
        let map: Map<String, Value> = held
            .iter()
            .take(MAX_LISTED)
            .map(|(a, k)| (a.clone(), Value::from(*k)))
            .collect();
        error = error.with_detail("held", Value::Object(map));
    }
    error
}

/// A library error met while a write is worked out, as 0.1's dispatcher mapped the
/// exception ooxml-edit raised (`map_exception`): a reference in the file that cannot be read
/// is `invalid_arguments` (its `ArgumentError`), a cell format `cellXfs` lacks `not_found`
/// (its `IndexError`); both are mended by Excel, the way out. Anything else is `internal`,
/// traced to `trace`.
pub(crate) fn write_error(error: SheetsError, trace: &str) -> ToolError {
    let refusal = match error {
        SheetsError::Address(_) => Refusal::InvalidArguments,
        SheetsError::NoCellFormat { .. } => Refusal::NotFound,
        _ => return ToolError::internal(error.to_string(), trace),
    };
    ToolError::refusal(refusal, error.to_string(), WayOut::one(Value::from(RESAVE)))
}

/// A refusal's way out: the call that reads what is there now (`xlsx_read` of `target`).
pub(crate) fn read_again(doc: &str, target: &str) -> WayOut {
    let mut arguments = Map::new();
    arguments.insert("doc".into(), Value::from(doc));
    arguments.insert("target".into(), Value::from(target));
    WayOut::call(TryCall {
        tool: "xlsx_read".into(),
        arguments,
        fill: Vec::new(),
    })
}

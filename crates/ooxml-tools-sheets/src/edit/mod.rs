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

#[cfg(test)]
mod by_block_tests;

pub use format::xlsx_format;
pub use manage_sheets::xlsx_manage_sheets;
pub use properties::set_properties;
pub use rows_columns::xlsx_rows_columns;
pub use set_cells::xlsx_set_cells;
pub use write_table::xlsx_write_table;

use crate::refusals::RESAVE;
use ooxml_base::Cancel;
use ooxml_fonts::OfficeTables;
use ooxml_opc::Package;
use ooxml_sheets::calculated::Versions;
use ooxml_sheets::cells::ReadSettings;
use ooxml_sheets::source::{CarriedFacts, Regions, SourceCache, TableReading};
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
    /// The Office tables its column widths are measured with (the font bundle's).
    pub office: &'a OfficeTables,
    /// What the workbook's versions keep of their formulas' calculations.
    pub versions: &'a Versions,
    /// Whether the call is cancelled.
    pub cancel: &'a dyn Cancel,
}

impl<'a> Head<'a> {
    /// The head read as a read of it is: a formula cell with its calculated value where it has
    /// no saved one a read keeps.
    pub(crate) fn tables(&self) -> TableReading<'a> {
        TableReading::new(
            (self.book, self.regions),
            (self.settings, self.sources),
            self.versions,
            self.cancel,
        )
    }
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

/// What an edit refusal's code says (0.1's `xlsx_agent.edit.EDIT_CODES`, now
/// [`crate::codes`]'s lines).
fn message_of(code: &str) -> &'static str {
    crate::codes::any_meaning(code).unwrap_or("the edit was refused")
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
